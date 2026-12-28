# Spec: the agent works from the owner's product intent

Status: CA1 to CA4 are built (PR #194 to #197). They were approved by the owner on 2026-12-27, as one queue. CA5 to CA7 are built too (sections 8
to 10). This spec covers CA1 to CA7.

## 1. Goal

What the owner decided about the product reaches the coding agent when it builds, whichever tool that is, and the owner can correct
its course while it works. The judgement stays with the owner and their agent. The app shows, collects and passes on.

## 2. One way to every agent

Context travels in three ways, and each works with any tool. Nothing depends on a feature of one tool.

| Way | When | What it carries |
|---|---|---|
| The hand-off file and the first prompt | When the owner starts a session | The brief, the "done when" checks and the open notes, as they are then |
| MCP, through `project-cli` | Whenever the agent asks | The same, as they are now |
| `AGENTS.md` | Always | How to ask: the section that the app offers for it names the tools. It holds no copy of the context, which would go out of date |

The text is made once, in `crates/project-core`. The preview, the prompt, the hand-off and the MCP answer all come from there, so
the owner sees what the agent gets.

## 3. Rules for all four

1. **Nothing new is written into a project.** The app reads the project's own files. Notes are kept in the app's data folder. The MCP
   server gets no new write.
2. **The share switch decides.** The brief, the checks and the notes are as private as an item's text. For a repository that is not
   confirmed public they are left out of prompts, hand-offs and MCP answers unless "share private items" is on for it. What is said instead: that
   it is withheld, and which files of the project to read (paths are never withheld). Unknown counts as private.
3. **Previewed first.** Where the owner starts a session, they can read exactly what it is given, before.
4. **Data, not orders.** Text from the project's files stands between data marks and is cleaned like the rest of a hand-off
   (`handoff::sanitize`), so that it cannot close the block. Only the owner's own notes ask for something, and they are named as such.
5. **Bounded.** Every text and list has a limit, and says when something was left out.
6. **Nothing is guessed.** What is not written down is named as missing.

## 4. CA1: the project brief

`crates/project-core/src/brief.rs`. Read from the project's files each time, never stored on its own.

| Part | Read from |
|---|---|
| Purpose, users, what it will not do | The sections of the design document whose headings say so, by the rules readiness uses |
| Goals and their success checks | The goals files ([README](../../README.md#goals)) |
| Open decisions and open risks | The decision and risk logs ([README](../../README.md#decisions-and-risks)); closed and withdrawn rows are left out |

- **Hand-off file:** a section "Project brief" before the queue, in full.
- **Prompt of an item, a branch, a worktree or "Plan next":** a short form in the prompt itself, because such a session has no file to read. It is cut to
  fit, never the task, and names `get_brief` and the files for the rest. For a worktree it is the brief of the main checkout. A copied prompt carries it too. The prompt that points at a hand-off file does not repeat it.
- **MCP:** `get_brief`, for one project.
- **App:** Plan, Brief shows the parts, where each was read, what is missing, and whether agents get it.

## 5. CA2: done when

An acceptance check in the words of the owner, one for each item, read from the tracker:

- a table column "Done when" (also "Acceptance", "Acceptance check" or "Acceptance criteria");
- `(done when: …)` in the row, as `(due: …)` is written;
- an indented line under a list row that starts with "Done when:".

It shows on the item's card and page. The hand-off, the item's prompt and the MCP tools that return the item carry it. The agent is asked to put a
"Done when" part in its pull request: the check, and how it was tried. For an item without one it states the check it used.
Add items takes one for a new item. The check of an existing row is changed on the item's page (section 9).

## 6. CA3: every agent connected

| Part | Claude Code | Codex | GitHub Copilot | Grok Build | Antigravity |
|---|---|---|---|---|---|
| Start from the app | was there | was there | new | new | new |
| Setup text for MCP, to copy | new | new | new | new | new |
| Seen while running | was there | was there | was there | new | new |
| Attributed in reports | was there | was there | was there | new | new |

- The launcher keeps its fixed list: a tool is looked up by name, never typed into a setting. Each new one has its prompt argument
  checked against its documentation, is quoted for each shell, and has a test.
- The setup text is shown to copy. The app does not write into the settings of another program.
- Signs of a tool that were taken from documentation and not seen in a repository count as low confidence, as before.
- Grok Build and Antigravity document no sign. They are attributed by a co-author trailer of exactly their name, or in Sessions by the
  `Oratio-Run` line of a session started here. Grok Build is reported to sign with Cursor's address; that name is no longer counted as Cursor.
- Copilot 1.0.129 and Grok Build 1.0.116 were checked with `--help` on 2026-12-27. Antigravity was not run: its commands are from its documentation.

## 7. CA4: guidance notes

`crates/project-core/src/guidance.rs`. The owner writes a note in the app: a correction, "do this next" or "stop this", for the project or for
one item. It is kept in the app's data folder until the owner marks it done or deletes it.

- **MCP:** `get_guidance` returns the open notes, newest first. The answers of the tools an agent works from (`get_project`, `get_queue`,
  `next_item`, `get_item`, `get_brief`) say how many are open, so that a running agent notices.
- **At the start:** open notes are in the hand-off and in the first prompt.
- **What a note may do:** it steers the work. It does not approve an item, lift a rule of the project or stand for a permission, and the
  answer says so.
- The app cannot tell whether an agent has read a note, and does not claim it: nothing in MCP reports it, because the MCP server may write only
  project drafts.

## 8. CA5: the Discovery page

`crates/project-core/src/discovery.rs`. Plan, Discovery shows five parts: target user, problem, evidence, riskiest assumption and the
cheapest way to try it.

- **Read from** `DISCOVERY.md` in the root, or else `docs/DISCOVERY.md`: the text below a `#` heading that names the part. The whole heading
  has to name it, so that "Test plan" or "API users" names none. A heading below a part that names another one belongs to that one.
- **Read safely.** No link is followed, the file is at most 200 KB of UTF-8 text, and each part at most 2000 characters. Code blocks and
  comments are not read.
- **Missing is said** for each part, and for the whole file. The page offers a template to copy (`discovery_template.md`).
- **Read-only.** The app writes no discovery file: its creation is not among the files of
  [guided-start.md, section 5](guided-start.md#5-starting-a-project-in-the-app), and adding it would widen the write rule.
- **Not given to agents.** It is in no hand-off, prompt, MCP answer or export, so the share switch has nothing to decide. Under Hide
  private its text is masked. A repository that is not checked out is not read.

## 9. CA6: edit direction

Decided by the owner on 2026-12-27: the app may change goals, what the product will not do, and item text, one change at a time with a preview.

`crates/project-core/src/edit_words.rs` plans a change and writes nothing; `src-tauri/src/project_files.rs` writes it, by the rules and behind the
switch of [Edit items](managed-program.md#65-step-11-add-and-edit-items-in-the-app).

| What | Where in the app | What is written |
|---|---|---|
| An item's text | The item's page | The text after the checkbox, or the cell of the column that names the task |
| An item's check | The item's page | The check where it stands: its column, `(done when: …)` or the line below. A new one goes into the column, else to the end of the text |
| A goal, its success check | Plan, Goals | The cell, or that part of the list row |
| What it will not do | Plan, Brief | The lines below that heading |

- The owner gets the words as the file has them, Markdown included. They are sent back with the new ones: when the file says something else by then, the change is refused.
- The file is read again as it would be. What was changed has to say what the owner wrote, and every other row, goal and section what it said before.
- **An item's text changes only the text.** Refused is one with which its id, state or priority would be another, one that another item has, and one after which an item in any
  tracker of the project would wait for something else.
- **Left to the file:** words that go on in the next line, a table row where no column surely names the task, a goal in a table without a column for its check, taking away a check that
  has a line of its own, words with a comment in them or inside a bold mark or link that starts or ends elsewhere, a section with headings or code in it, and one that shares its heading with what the product is for or who uses it.
- Rows of other projects that name an item by its text are not checked. The form says so.
- Notes on an item without an id are kept under its old words. The item's page says so.
- An approval of a run goes by the item's text (of a long one, its first 240 characters). The app tells the owner to approve again after a change.
- Not in it: adding or taking out a goal, and what the product is for and who uses it.

## 10. CA7: priorities and the first version

Which goal an item is for, its rough value and effort, and what is in the first release, as the project's files say it. The marks are read where
owners, due dates and milestones are (`crates/project-core/src/planning.rs`); an item is tied to its goal as before (`goals.rs`).

| What | In a row | As a table column | Read as |
|---|---|---|---|
| Goal | `(goal: G1)`, or the id anywhere in the text as before | Goal, Goals | The ids of [goals](../../README.md#goals) |
| Value | `(value: high)` | Value | high, medium, low (h, med, m, l) |
| Effort | `(effort: small)` | Effort | small, medium, large (xs, s, med, m, l, xl; low and high) |
| Cut line | `<!-- cut line: first release -->` on a line of its own | A row that says only `Cut line: first release` | The first one in a file. What stands above it is in the first release |

- **Shown** in Plan, Priorities: the open items above the cut line, below it, and in files without one, each with goal, value, effort and what is missing: no goal,
  an unknown goal, no value, no effort, a word that cannot be read. An item's page says the same. That no file has a cut line is said too.
- **Nothing is ordered or decided by it.** The queue, the lead runner and P0 to P3 are as before.
- **No new write.** The marks go into an item's text with the edit of section 9, or by hand. The cut line and the columns are written by hand.
- **A mark hides nothing.** An item's text and hash are made as before, so an approval of a text that a mark was added to is out of date. Only where the first two
  cells of a table row are both marks, its text is of the next ones, or many rows would have the same. The title leaves out
  the cells of these three columns, so that they do not push out words such as "blocked by" or "depends on". Only a cell that holds nothing but the mark is
  left out: other words there stay part of the title, beside its two cells. A Goal column in front of the others is the row's own id or name and no mark,
  unless the table has an ID and a Task column too. Branches, unfinished jobs of the lead runner, run logs and the check
  for an item that is there already know the item by its words without marks, so writing or changing one starts nothing twice.
  Two rows that differ only in their marks are therefore held by one branch, and the second is not approved while a job of the first is under way.
- **The cut line is no item**, and the rows around it are read as if it were not there. A comment ends a table on GitHub, so a table has the row.
- **Private as an item's text.** Under Hide private the words that could not be read are left out; ids and levels stay. In answers for a repository that is not
  shared all of it is left out but the place of the cut line. An MCP row has `goal`, `value` and `effort` only where the item's
  text may go out too, and only when they are written down.
- **Limits.** Put the marks at the end of a text: one in front hides an id at the start. In a row with more or fewer cells than its table no cell is taken for a mark.
  Of a repository that is not checked out, the goal, value, effort and cut line are read, but not owners and dates, as before.

## 11. Not in this spec

- Fetching on a click (CA13).
- Ordering the queue by value and effort, more than one release (CA12), and setting the cut line in the app.
- Agents that write decisions, risks or answers back (CA9).
- Lead runner jobs. They keep their own prompt ([lead-runner.md](lead-runner.md)).
