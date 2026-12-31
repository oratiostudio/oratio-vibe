# Spec: the agent works from the owner's product intent

Status: CA1 to CA4 are built (PR #194 to #197). They were approved by the owner on 2026-12-27, as one queue. CA5 to CA8 are built too (sections 8
to 11), CA10 (section 12), CA11 (section 13), CA12 (section 16), CA13 (section 17), CA14 (section 18), CA15 (section 19) and CA16 (section 20). This spec covers CA1 to CA16.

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
  project drafts and proposed decisions and risks.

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

Which goal an item is for, its rough value and effort, and what is in the first release, as the project's files say it. Read in one place
(`crates/project-core/src/marks.rs`) and in one strict form. An item is tied to its goal as before (`goals.rs`).

| What | At the very end of a list row | As a table column | Can be |
|---|---|---|---|
| Goal | `(goal: G1)`, `(goal: G1, G2)` | Goal, Goals | Ids as [goals](../../README.md#goals) have |
| Value | `(value: high)` | Value | high, medium, low |
| Effort | `(effort: small)` | Effort | small, medium, large |
| Cut line | `<!-- cut line: first release -->` on a line of its own | A row that says only `Cut line: first release` | The first one in a file. What stands above it is in the first release |

- **One rule.** Marks are taken out before anything else is read. A row with marks is read as the same row without them, and a cell with a mark as an empty
  one. So its text, hash, name, approval, what it waits for and what blocks it are the same, and writing or changing a mark in a list row or an empty cell changes none of them.
- **All else is text**, as before CA7: another word (`(value: 5)`), a mark in the middle of a row, in code or in an acceptance check, two of one kind, a mark without
  which less than three characters would name the row, a link, and an id that can hold a row: an open question, a pull request or P0 to P3. The first column of a table names the row and is never a mark, whatever it is called.
- **Shown** in Plan, Priorities: the open items above the cut line, below it, and in files without one, each with goal, value, effort and what is missing: no goal,
  an unknown goal, no value, no effort. An item's page says the same. That no file has a cut line is said too.
- **Nothing is ordered or decided by it.** The queue, the lead runner and P0 to P3 are as before. An approval does not cover a mark, and a mark starts and allows nothing.
- **No new write.** The marks go into an item's text with the edit of section 9, or by hand. The app keeps them at the end when it writes a check or a priority. The
  cut line and the columns are written by hand.
- **Private as an item's text.** Only ids and levels are read, and they stay under Hide private, as row ids do. In answers for a repository that is not shared all of
  it is left out but the place of the cut line. An MCP row has `goal`, `value` and `effort` only where the item's text may go out too, and only when they are written down.
- **Known limits.**
  - A row that had such a mark or cell before this version gets another text and hash once. An approval of it has to be given again, and a branch or log that
    was named with the words of the mark may not be found.
  - A `—` or `-` in a Value, Effort or Goal cell is part of what an approval covers, as before. Writing a mark over it makes the approval out of date.
  - In Add items, a check or an item to wait for that is chosen in the form goes in front of the marks. One typed behind them makes them text.
  - A mark in a tracker of owner work, decisions or risks is left out of the text and not shown in Priorities, which lists roadmap items.
  - A `(goal: G12)` is no longer a name by which a row that says "depends on G12" finds the item.
  - A branch that an agent names with the words of a mark may not be found as the item's.
  - Rows that differ only in their marks are the same item twice, as two equal rows were before.
  - A word that cannot be read is not reported as such: the item has "no value". In one of the first two cells of a row it is also part of the text, as any cell.
  - In a row with more or fewer cells than its header no cell is a mark. Of a list row that goes on in further lines, only the first line can end in marks.
  - A comment ends a table, as it does on GitHub, so a table has the row.
  - An approved item that is no longer in the file is handed over without the goal it was marked with.
  - Of a repository that is not checked out, the goal, value, effort and cut line are read, but not owners and dates, as before.

## 11. CA8: design review

`crates/project-core/src/design_review.rs`. Plan, Design review shows the key user flows, the screens of each change and the owner's approval.

| What | Where in the project | Form |
|---|---|---|
| Flows | `docs/FLOWS.md` | A `## ` heading for each flow. Below it `Who:` and `Goal:`, each on one line, and steps as `1.` |
| Screens | `docs/screens/<item id>/` | PNG files, shown in the order of their names. The id is written as the tracker has it |

- **Missing is said:** the file, a flow's who, goal or steps, and an id that no item has. Other text below a flow is not shown, and the page says that there is more.
  The page offers a template to copy (`flows_template.md`).
- **Read safely.** No link is followed, on the way or at the end, and nothing outside the project is read. An image is a PNG by its name and its parts, whole up to its end mark and not animated, at most 3 MB,
  16 000 pixels on a side and 40 million in all, and a change has at most 10 with 80 million together. The images reach the window as `data:` addresses, which its content security policy allowed before.
- **The approval is for the content.** It holds the SHA-256 digest of the names and contents of all images of the change. The owner opens the screens first, and every one has to be drawn; screens that change meanwhile are not swapped in unseen. The app approves
  only the digest of what was shown, and refuses when the files are others by then. After any change the state is "needs approval again". With a file in the folder that is
  not shown (hidden files aside) there is nothing to approve, so that no approval covers what was not seen.
- **Kept in the permanent record**, in the app's data folder, and nowhere else: a `screens` line for each approval and each withdrawal, with the item id and the digest, no file name. The last one
  counts. Worktrees of a repository share it. The record refuses links.
- **It decides nothing.** No run, merge or item waits for it, and it approves no work.
- **Not given to agents.** It is in no hand-off, prompt, MCP answer or export. Under Hide private the text is masked and no image is read or shown; ids and states stay.
- **Not in it:** taking screenshots (AR12) and the UX reviewer (AR13), which are not decided.
- **Known limits.** An item without an id has no screens. No other image format is read. Two items with one id share a folder, and the title of the first is shown.
  Images that were approved once and come back unchanged are approved again, unless the approval was withdrawn. The audit export does not list approvals.
  A repository that is not checked out is not read. The page is read when it opens, with each update of the project and with "Read again", not when only an image changes. Each time, the images of all approved
  changes are read again, without a cache, so many large ones make it slow.

## 12. CA10: the Quality bar

`crates/project-core/src/quality.rs`. Plan, Quality bar shows a short built-in list (`quality.json`) of security, privacy, accessibility and
speed checks for the kind of app, and which of them the project says are done. The app runs none of them and checks no tick.

- **The kind** is the owner's answer to "What kind of app is it?" of the survey ([guided-start.md, section 4](guided-start.md)): website or web
  app, phone app, desktop app or game, service, script or library, or documents only. With no answer, or one in own words, there are no checks,
  and the page says where to answer.
- **Read from** `QUALITY.md` in the root, or else `docs/QUALITY.md`. A check counts only as `- [x] ID` or `- [ ] ID` at the start of a line,
  optionally followed by `: a note`, for example `- [x] WEB-SEC1: tried with curl`. Of two lines for one check, one that is not ticked counts.
  Other checkbox lines, and ids of another kind, are counted and not used.
- **Read safely.** As the Discovery file: no link is followed, at most 200 KB of UTF-8 text, code blocks and comments are not read. A note is
  shown with at most 300 characters.
- **Said:** a missing file, a file that was not read, and each check that is not done or not mentioned. A template to copy has every check of
  the kind unticked; with a file there already, only the checks no line names, so that adding them unticks nothing.
- **Read-only.** The app writes no quality file. Nothing of the page is in a hand-off, prompt, MCP answer or export, and it uses no network.
  Under Hide private the notes and file places are hidden; the app's own checks, ids and ticks stay.
- **Known limits.** One kind for each repository. The lists cannot be changed or added to by a project. A tick has no date and does not expire.
  A repository that is not checked out is not read. The page is read when it opens and with each update of the project.

## 13. CA11: Try it

`crates/project-core/src/try_it.rs`. Plan, Try it lists every goal and every item of the trackers with what to try, and the owner marks each pass or fail.

- **What to try** is what is written down already: the success check of a goal and the "done when" of an item (section 5). Without one the
  page says that there is nothing to try. Goals come first, then done items, those in progress and the others; in each group what has a check comes first, 30 at a time.
- **A mark is for the words of the check.** It holds the SHA-256 digest of the check as shown. A check with other words has to be tried again. One that the
  app has cut off (it ends in "…") cannot be marked, so that no mark covers words that were not seen.
- **Kept in the permanent record**, in the app's data folder, and nowhere else: a `tried` line with goal or item, its id (of an item without one,
  the hash of its text), the digest and pass, fail or taken back. No text. The last line for a check counts. Worktrees of a repository share it.
- **A fail offers a new item**, such as `Fix CA2 "Done when": it failed its check on 2026-12-28 (done when: …)`. It opens [Add items](managed-program.md#65-step-11-add-and-edit-items-in-the-app)
  with the text filled in: the same preview, switch and guards, and no other write. While "Edit items" is off, the text is shown to copy.
- **It decides nothing.** No item is finished, started or blocked by a mark.
- **Not given to agents.** Marks are in no hand-off, prompt, MCP answer or export. Under Hide private titles and checks are masked and nothing can be marked; ids and states stay.
- **Known limits.**
  - An item without an id whose text changes, a check in its row included, is shown as not tried.
  - Two items with one id share a mark when their checks are the same; when one of the two checks changes, the other one can say so too. A check that gets its old words back has its old mark back.
  - Of a check below its row, and of a goal in a list, only the first line is read, shown and marked, so a change in a further line is not noticed. White space and Markdown marks are not part of the words.
  - The new item carries the check only when both fit in 300 characters and the check has no Markdown marks, such as `**` in a path, that would be read differently in the new row. The title is quoted up to a comma, a bracket or words such as "depends on". A second one for the same item on the same day is refused as a duplicate.
  - The mark does not know the item that was added for it. The audit export does not list marks.
  - Without a readable GitHub address, marks made for one are left out, and the page says so. A repository that is not checked out has no marks.

## 14. CA9: proposed decisions and risks

`crates/project-core/src/proposals.rs`. Over MCP, `propose_decision_or_risk` lets an agent propose one decision or one risk for a listed project. The
owner decided on 2026-12-28: only under a switch of its own, off by default, only into the app's data folder, and confirmed by copying the row into the project's own file.

| Field | Is |
|---|---|
| `name` | A project of the scan, by its name or, where two have the same name, its path |
| `kind` | `decision` or `risk` |
| `text` | The question or the risk, at most 300 characters |
| `answer` | The proposed answer, required for a decision, or the mitigation, at most 600 characters |

- **Refused** while the switch "Let connected AI tools propose decisions and risks" (Projects, AI drafts) is off, for a repository that is private, internal or of unknown
  visibility unless "share private items" is on (the rule of guidance notes, worktrees included), for one that is not checked out, and with any other field.
- **Counts as nothing.** The log, "Needs you", the brief, hand-offs, prompts, exports and MCP answers read the project's files, not the proposals. No tool lists a proposal or says
  what became of it. Home shows one line while something waits, which opens Projects, AI drafts. That dialog lists the proposals of all projects.
- **Confirmed by hand.** Plan, Decisions and risks shows each with "Copy row" and "Discard". The row has the columns of the files that New project creates: ID, Date, Question, Decision, By and Status, or ID, Date, Risk, Mitigation,
  Owner and Status. The ID is left empty for the owner, and the heading is shown with it. A decision's row says the day of the copy, "owner" and "Decided", as when the owner answers one in the app; a risk's says "open" and names nobody.
  There is no "Add to file" button and no write into a project.
- **Data, not instructions.** Text is one line without characters that show nothing, and is shown as text. In the row every backslash and every pipe is escaped (the app's own log shows such a backslash doubled), and `<` before a letter, `/`, `!`
  or `?` gets a space, so that neither the row nor its table ends early.
- **Kept** in `proposals.json`, with the switch in `proposals-allowed.json`. Written under a lock, links refused, a file that cannot be read never written over. At most 20 wait in a
  project and 200 in all; the same proposal twice is kept once. Worktrees of a repository share them.
- **Hide private** masks the texts and takes away both buttons. Home then names no project.
- **Known limits.**
  - The app cannot tell whether a copied row was pasted, so the owner discards the proposal afterwards. A discarded one can be proposed again.
  - The row has fixed columns. For a table with others the owner changes it. A link or image in the text stays as Markdown and works once it is in the file.
  - Proposals made before a repository became private, or before a switch was turned off, stay until they are discarded. Those of a folder that was moved or is no longer scanned are only in AI drafts, with the name the project had.
  - The permanent record and the audit export do not list proposals. Which tool made one is not known.

## 15. Not in this spec

- Ordering the queue by value and effort, and setting the cut line in the app.
- Agents that write answers to open decisions, or guidance notes, back.
- Lead runner jobs. They keep their own prompt ([lead-runner.md](lead-runner.md)).

## 16. CA12: the Release page

`src/lib/release.ts` and `crates/project-core/src/release.rs`. Plan, Release shows one version at a time.

- **A version** is what the files already say, and nothing new is added for it: the first release is the rows above the cut line (section 10),
  and every milestone (`Milestone` column or `(milestone: v1)`, [managed-program.md, 6.4](managed-program.md)) is a version too. Only rows of
  the project's own files count, not issues or code comments. With neither, the page says how to write one.
- **What it holds:** the done items, and the open ones under the checks. How many open rows say nothing about a version is said: those
  without a milestone, or for the first release those in a file without a cut line.
- **Checks before release**, from what is written down and marked: the open items; of all items of the version, the Try it marks that failed,
  are for other words, are missing or cannot be given, and the items with no "done when"; and the Quality bar ticks of the whole project.
  The app runs none of them, and gives no verdict on whether to release.
- **Release notes:** a draft in Markdown from the titles of the done items, shown to copy. Owner, due and milestone marks in brackets, and the cells of those table columns, are
  left out, and backslashes, `` ` ``, `*`, `_`, brackets and `<` `>` are escaped. At most 200 items are named.
- **How to roll back:** `ROLLBACK.md` in the root, or else `docs/ROLLBACK.md`, shown as written, code blocks and comments included. No link is
  followed, at most 200 KB of UTF-8 text is read and at most 100 lines or 4000 characters are shown. When it is missing or empty the page says
  so and offers a template (`rollback_template.md`).
- **Read-only.** The app releases, tags, publishes, pushes, rolls back and runs nothing, and writes nothing. Nothing of the page is in a
  hand-off, prompt, MCP answer or export. Under Hide private the titles, milestone names, notes and rollback steps are hidden.
- **Known limits.**
  - A version has no date, tag or released state, and nothing is read from git tags or GitHub releases.
  - Goals are not part of the checks, only items are.
  - Lists show 30 items and count the rest.
  - The notes are item titles, so they can name what should not go out, and an `@name` in one mentions that account where the notes are posted on GitHub.
  - A repository that is not checked out has no milestones, marks or rollback file; only its cut line is read.

## 17. CA13: cloud agents and fetching on a click

`src/lib/cloud.ts`, `src/components/CloudWork.tsx` and `src-tauri/src/fetch.rs`. Advanced, Branches & PRs.

- **Cloud work** shows through open draft pull requests, which the scan already reads. Each is listed with the items that the Graph ties it to
  (the row's number, the id in the title, or the branch name), its checks, author and age. "Not here" means that the folder has no branch of
  that name. Home's "Running now" says so too. Dependency bumps are left out. The app opens no pull request.
- **The hand-off** says that an agent may open its pull request early, as a draft.
- **Fetch from GitHub** is a button. **Refresh** on a project's page does the same fetch before it reads the project, when GitHub lookups are
  on and the origin is on github.com; if the fetch fails it still reads, and says so. Pull from GitHub fetches too. Nothing else calls it: no
  page load, scan, timer, command line or MCP tool. It takes a project that a new search of the saved folder finds.
- **What it writes:** objects, and `refs/remotes/origin/` with its reflog. It removes no ref. No local branch, tag, working file, index, `FETCH_HEAD`,
  configuration or `origin/HEAD`. All positions are saved, or none, and each only while the one read before still stands.
- **How the repository's configuration is kept out:** the download runs in an empty temporary git folder in the app's data folder, with its own
  configuration, that shares only the object store. The machine's git configuration and `GIT_*` variables are not used either.

| Way in | What stops it |
|---|---|
| Hooks | `core.hooksPath` is the null device. Hooks defined in the configuration (`hook.*`), which that does not stop: refused |
| `core.sshCommand`, `ext::`, `remote.*.vcs`, `insteadOf` | The address is made from owner and name as `https://github.com/...`; `GIT_ALLOW_PROTOCOL` allows only https |
| `remote.origin.fetch`, `tagOpt`, `prune` | Fixed refspec into a namespace of the temporary folder, `--no-tags`, `--no-prune` |
| Submodules, maintenance, gc, `fsmonitor` | Switched off, and not configured where the download runs |
| `credential.helper`, `askPass`, prompts | Only `gh auth git-credential`, for github.com alone; no terminal, no window and no `~/.netrc` |
| `extensions.*`, such as `refStorage` with the address of another repository | Only known ones pass, and `refStorage` only as `files` or `reftable` |
| A tracking ref that points at a branch, or a link in the git folder | The ref is replaced and not followed; a link where git would write is refused, and so is a folder there that cannot be listed |
| A git folder that leads on to another (`commondir`), or a `reftable` list that names files elsewhere | Refused |
| `HEAD` on a tracking ref, so that git also writes the log of `HEAD` | Refused. The name in the reflog is always "Oratio Vibe", never the one in the configuration |

- **Time limit:** 120 seconds for the download, then git and the programs it started are ended. Saving gets ten minutes, and git is asked to stop before it is ended, so that it takes its lock files away.
- **Errors** are fixed sentences. What git prints, which can hold an address, is never shown.
- **Hide private** hides titles, branches, authors and item texts. Nothing of this is in an MCP answer.
- **Known limits.**
  - A cloud agent that has not opened a draft pull request is not seen, and the app cannot tell a cloud agent from a person on another computer.
    At most 40 open pull requests are read.
  - Only an `origin` on github.com. Shallow and partial clones, SHA-256 repositories, those that several
    users share (`core.sharedRepository`) and folders that belong to another user are refused. A repository that only an SSH key can
    read needs `gh` signed in. A proxy or certificate set in git's own configuration is not used.
  - All branches are fetched, also in a clone of a single branch. Branches deleted on GitHub stay, and one that blocks a new name stops the fetch.
  - The fetch removes no ref. So a lead runner branch (`queue/`) that was fetched and then deleted on GitHub still holds its item: Hand to agent
    shows it on hold, "claimed by branch queue/...", and has no button to take it back. `git fetch --prune` in a terminal ends that.
  - On a disk that takes upper and lower case as the same, as on most Macs and Windows, nothing is fetched while two branches on GitHub differ only in that.
  - "Not here" is not said in a folder with 60 local branches or more, because the scan lists only 60. A fork's branch is always "not here".
  - A branch whose name is not UTF-8 is left out.
  - A fetch that was stopped can leave unused objects, which git removes in time.
  - It does not update the folder: the items are read from the files as they are.

## 18. CA14: the Feedback inbox

`crates/project-core/src/feedback.rs`. Plan, Feedback shows the open GitHub issues of the project and notes that the owner pastes, and turns one into an item.

- **Issues** come from one `gh issue list` with fixed arguments: the 50 newest open ones, with number, title, date and the first 2000 characters of the text.
  GitHub is asked when the page opens and on "Read the issues again", never by a scan or an update, and only while "GitHub PRs" is on. The limit is 20 seconds.
  The answer is not kept. A failure is a fixed sentence, without what `gh` printed.
- **Pasted notes** are kept in `feedback.json` in the app's data folder: at most 2000 characters each, 50 in a project and 500 in all, the same text once. Written under
  a lock, links refused, a file that cannot be read never written over. Worktrees of a repository share them. "Remove" deletes one.
- **An item from one.** The owner chooses a goal, or "No goal", and "Make an item" opens [Add items](managed-program.md#65-step-11-add-and-edit-items-in-the-app) with
  the text filled in, such as `Export is slow (issue 12) (goal: G1)`: the same preview, switch and guards, and no other write. While "Edit items" is off, the text is shown to copy.
  The goal is the mark of section 10, so only goals whose id can be a mark are offered. Of a note, the first line becomes the item.
- **An outsider's words are data.** They are shown as text: no link, image or Markdown is drawn. In the item only letters, digits and `' ? ! % + - ,` stay, and a dot between
  digits; an id such as `G2` is put in small letters; at most 120 characters. The page says so when a sign such as the `#` of "C#" is left out. The result is then read back with the app's own readers. If it still says more than its
  words (a state, an id, a priority, a goal, a pull request, a check, something it waits for, or a word that holds it, such as "blocked"), the item only names the feedback, as `GitHub issue 12`, and the page says why.
- **Not given to agents.** Nothing of the page is in a hand-off, prompt, MCP answer or export. An item that the owner adds is one like any other, and agents read its text.
- **Nothing is written to GitHub.** No issue is closed, labelled or answered.
- **Hide private** masks titles, texts and errors and takes away all buttons but the one that reads the issues; issue numbers and dates stay.
- **Known limits.**
  - The app does not remember which feedback became an item. Remove the note, or close the issue on GitHub, yourself.
  - Pasted notes go by the project's folder. After it is moved or renamed they are not shown, stay in `feedback.json` and count toward the 500. They are back when the
    folder has its old place again; to be rid of them, delete the file, which holds the notes of all projects.
  - The words that are left can still mislead or read as an order, so the owner reads the item before saving it. A row that already says "depends on" some words can find
    the new item by them, as with any new item.
  - The scan reads issue titles as before, for the Board, and MCP gives those of a public or shared repository as it did. This page changes nothing there.
  - Only an `origin` on github.com. Comments, labels, authors and closed issues are not shown. The text of an issue is not kept with the item.

## 19. CA15: goal results

`crates/project-core/src/goal_results.rs`. Plan, Goals shows under each goal and its success check the latest value the owner recorded, with its date, and the earlier ones.
Where there is no check or no value, the page says so.

- **The owner measures.** The app collects nothing, sends nothing and asks no service. A value is one line of text the owner types, at most 200 characters, without
  control or hidden characters. It does not say whether the goal is reached, and it finishes, starts and blocks nothing.
- **A value is for the words of the check.** It holds the SHA-256 digest of the check as shown, as a mark of section 13 does. A value for other words stays and is
  marked "for an earlier wording". Without a check, or with one that the app has cut off, nothing can be recorded.
- **Kept in the permanent record**, in the app's data folder, and nowhere else: a `goalResult` line with the goal's id, the digest and the value; no words of the
  goal or check. Nothing is written into the project. Worktrees of a repository share it.
- **Take back** hides one value. It adds a line that names the value's line; the value stays in the record file, which is never rewritten.
- **Not given to agents.** Values are in no hand-off, prompt, MCP answer or export. Under Hide private checks and values are masked, and nothing can be recorded or taken back.
- **Known limits.**
  - A value goes by the goal's id. A goal that gets the id of an old one shows its values, marked as for an earlier wording when the checks differ. The values of a
    goal that is not in the files any more are not shown.
  - Of a goal in a list, only the first line of the check is read, so a change in a further line is not noticed. A check that gets its old words back counts its old values again.
  - The date is the day of recording; there is no field for the day of measuring.
  - Characters that join emoji, such as a zero-width joiner, are refused.
  - Without a readable GitHub address, values recorded for one are left out, and the page says so. A repository that is not checked out has none.

## 20. CA16: the Operate checklist

`crates/project-core/src/operate.rs`, with the lines in `operate.json`. Plan, Operate shows nine fixed lines in three groups: monitoring, backup and incident.

- **Only for a service.** The list is off for every project until the owner ticks "Runs a service" on the page. The app does not work this out from the survey or the files.
  Turning it off hides the list and keeps the marks.
- **A line is done only by the owner's mark**, with an optional note of one line, at most 200 characters, without control or hidden characters. Without a mark the line
  says "Not done". The app checks no server, backup or file, uses no network and gives no verdict. A mark can be taken back.
- **A mark is for the words of the line.** It holds their SHA-256 digest, as a mark of section 13 does, so a line that a later version of the app words otherwise is
  not done again, and says that an earlier wording was marked.
- **Kept in the permanent record**, in the app's data folder: `operate` lines with the switch, a mark (the line's id, the digest and the note), or the `seq` of a mark that is taken back. Take back names the mark that the page showed. Nothing is
  written into the project. Worktrees of a repository share them. A record file is never rewritten, so a note that was taken back stays in it.
- **A work item from a line that is not done.** "Make an item" opens [Add items](managed-program.md#65-step-11-add-and-edit-items-in-the-app) with the app's fixed words for it: the
  same preview, switch and guards, and no other write. While "Edit items" is off, the text is shown to copy.
- **Not given to agents.** The page, marks and notes are in no hand-off, prompt, MCP answer or export. Under Hide private notes are masked, and nothing can be marked or switched.
- **Known limits.**
  - The list is the same for every service and cannot be changed by a project. No operations specialist has reviewed it.
  - A mark says what the owner said then. It does not age: a backup marked as done last year still shows as done, with its date.
  - The app does not remember which lines became items, so the same item can be added twice. An item that is finished does not mark its line.
  - To change a note, take the mark back and mark it again.
  - A repository that is not checked out has no list. Without a readable GitHub address, marks recorded for one are left out, and the page says so.

## 21. CA17: Look back

`crates/project-core/src/look_back.rs`. Plan, Look back shows the project's milestones, as the Release page takes them, and which are finished.

- **Finished** means that the milestone has items and every one of them is done. Only then can a lesson be written.
- **A lesson** is one line the owner types, at most 200 characters, without control or hidden characters. A milestone has at most 20. It can be taken back.
- **Kept in the permanent record**, in the app's data folder, and nowhere else: a `lookBack` line with the SHA-256 digest of the milestone's text and the lesson,
  or the `seq` of a lesson that is taken back. No words of the milestone. Worktrees of a repository share it.
- **A rule is copied by hand.** Each lesson is shown as `- <lesson>`, the words as typed, without a list marker or task box
  that was typed or pasted in front. The app appends nothing and writes nothing into the project: the only
  writes into projects stay those the project rules list.
- **Is it there?** The page reads `AGENTS.md` at the root of the folder, at most as much as the Discovery page reads of a file, and refuses a link. It says whether a line,
  without the spaces around it, is exactly the rule.
- **Not given to agents.** Lessons are in no hand-off, prompt, MCP answer or export. Under Hide private milestones and lessons are masked, and nothing can be written,
  copied or taken back.
- **Known limits.**
  - A lesson goes by the milestone's text. When a milestone is renamed or removed, its lessons are not shown; they come back with the same text. Only the first 80
    characters of a milestone are read, as everywhere in the app.
  - The check is for one exact line: a rule that was reworded, or marked with `*`, counts as not there, and a line in a code block or comment counts as there. Only the
    checked-out branch is read, and no `CLAUDE.md` or other file.
  - The words are not escaped, so a lesson with Markdown or HTML in it is read as such where it is pasted. Read the line before you copy it.
  - A repository that is not checked out has no lessons. Without a readable GitHub address, lessons recorded for one are left out, and the page says so.
  - A taken back lesson stays in the record file.
  - After the repository on GitHub is renamed or moved and `origin` follows, lessons recorded under the old name are not shown, and nothing says so.
  - While the GitHub address cannot be read, no lesson is added to a project that has lessons recorded for one.
