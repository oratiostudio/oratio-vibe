# Spec: guided start and onboarding

Status: GS1 to GS6 are built, and so is MP11, which brought the hold on new items. The owner approved GS1 to GS3, and later the write rule for GS4 to GS6 and MP11, on 2026-12-24 (section 9).

## 1. Goal

People new to vibe coding often start with a prompt and find out later that there is no design, no tests, no protected
branch and an API key in the code. A project started with this app should have those things before its first work item, and a
project that is already under way should be able to catch up.

Asked for by the owner on 2026-12-23:

- A project can be started in the app, or by an AI that is connected to the app's MCP server. The app tells the AI what it needs.
- Decisions are a survey with multiple-choice answers, recorded in the app.
- No work item is created while something it depends on is missing.
- A project that is already under way can be onboarded: its gaps are found and corrected.
- It says that projects built this way generally use more tokens.

## 2. Non-goals

- The app writes no application code and picks no product idea.
- It changes no setting on GitHub. It says what to set, and checks it.
- No promise that a project is secure. It checks that named things exist, not that they are good.
- No account, server or telemetry. Everything stays on this computer, apart from files the owner has written into the project.

## 3. The list of needs

One list for a new project and for one under way (`readiness.rs` in `project-core`, with its words in `readiness.json`). Each need has an id, a question in plain
words, why it matters in one sentence, how it is checked, and whether it is **required** or **recommended**.

| Need | Required | How it is checked |
|---|---|---|
| What it is for, who uses it, what it will not do | yes | A design document with those headings (`docs/DESIGN.md`) |
| How we know it works: a success check per goal | yes | `GOALS.md` (MP7) |
| Kind of app, language, where it runs | yes | Answer, compared with what Toolchain finds |
| Tools and services it depends on, and whether they are installed | yes | Toolchain, `[[tools]]` in the manifest |
| What data it keeps, and whether any is personal or about payments | yes | Answer |
| Where secrets are kept | yes | Answer, and `.gitignore` covers the usual secret files |
| Rules for coding agents | yes | `AGENTS.md` |
| Tests and a check that runs them on every pull request | yes | A workflow that runs on pull requests |
| Protected default branch | yes, when it is on GitHub | Guardrails (MP4) |
| Known risks | recommended | `RISKS.md` (MP8) |
| Decisions so far | recommended | A decisions file (MP8) |
| Who reviews, secret scanning, dependency alerts | recommended | Guardrails (MP4), CODEOWNERS |
| Licence, and public or private | recommended | `LICENSE`, visibility |
| Lead prompt | recommended | `prompts/dev-lead.md` |

A need is **met**, **missing**, **not checked** (with the reason) or **set aside** (the owner said why). "Not checked" never counts
as met. Finding a file shows that it is there, not that what it says is right, and the screen says so.

Some answers add needs. Personal data or payments adds "how it is protected and deleted" and "who may see it" as required.

## 4. The survey

**Sees.** One question at a time, with two to five choices, the recommended one first and marked, a sentence on what each means, and
room for an own answer. Back, skip and come back later. Next to it, what is met and what is missing.

- The questions come from the list in section 3. No AI is needed to answer them.
- Each answer is one line in the project's permanent record: the question, the choice, who gave it (`owner`, or `suggested by an AI`
  until the owner confirms it) and when. A later answer is added; the earlier one stays.
- Answers can be private text: masked under Hide private, and left out of exports wherever titles are.

**The disclaimer** is shown before the first question and in the MCP answer, and has to be accepted once per project:

> Projects built with Oratio Vibe generally use more tokens. Design documents, tests, reviews and other guardrails take extra work
> from your AI tool. They are there to make your code and project as safe and secure as they can be, but they are not a
> guarantee. You can set recommended practices aside; required ones stay on.

No number is given, because none has been measured.

**As built (GS2).** `survey.rs` in `project-core`, with its words in `survey.json`; "Answer the questions" on Safety, Readiness. It asks only what files
cannot say: five questions, and two more when the project keeps personal data or takes payments (an own answer about data counts as such data).
A choice is marked as recommended only where one is safer than the others; none is for the kind of app or where it runs. The questions about goals, design and
rules come with GS4, which can write their files. A recommended need can be set aside with a reason; a required one cannot. Holding back new items, and
setting that hold aside, comes with the first step in which the app makes items. Each answer, reason and the accepted notice is one `survey` line of the
record, by `owner`; one saved as an AI tool had suggested it is marked `suggested` (GS6). In an audit export the owner's words are left out wherever titles are.
A "yes" to other programs asks which ones, and the app looks for them (added on 2026-12-24, after the owner's first try: the GitHub CLI had no place to go).

**As built (GS11).** A checked-out repository with a question that is asked and not answered, or a "yes" without saying which ones, is
flagged on its card, its page and Home with how many there are, also when none was answered yet. "Answer the next one" opens the survey
there. The count comes from the questions in `survey.json`, so questions added later are counted. Under Hide private a private project
shows no number and no button, and the copy that leaves the app for a repository whose text is not shared holds no count.

**Two changes of 2026-12-24**, after the owner had answered for two more projects. "Documents or decisions, no app" is a kind: it is not asked where it runs, and tests on
every pull request are not required of it. That is the one exception to "all nine are required", approved by the owner. And a program can be marked
"optional" after its name, so that it never holds a project back.

## 5. Starting a project in the app

1. "New project" on Projects: a name and a folder, chosen with the system's own dialog.
2. The disclaimer, then the survey.
3. A preview of every file, exactly as it will be written: `docs/DESIGN.md`, `GOALS.md`, `RISKS.md`, `DECISIONS.md`, `AGENTS.md`,
   `prompts/dev-lead.md`, `.gitignore`, `.agentic/project.toml` and an empty `ROADMAP.md`.
4. "Create" writes them, once every required need that a file or an answer can meet is met.
5. What the owner has to do on GitHub is listed as steps, checked again by Guardrails.
6. Work items come last. "Add items" stays closed, and says what is missing, until the required needs are met.

An existing file is never overwritten. The app makes no commit and no push. If the folder has no Git, it says how to add it.

**As built (GS4).** "New project" on Projects, in four steps: the folder, the questions, a page about the project (what it is for, who uses it, what it
will not do, and goals each with a check), and the files. A folder without Git comes first with `git init` to run: the record, the scan and the
questions need a repository. The files need every question answered and every text filled in; an answer in own words is enough here, though the list of needs
still asks for a choice where only one can be judged. The words come from `project_draft.rs` in `project-core`, and `project_files.rs` in the app writes
them, only if the preview is still true. A file that does the same under another name (`PRD.md`, `docs/GOALS.md`, a roadmap, backlog, plan or to-do list) is kept and used instead. The survey's
answers become the first rows of `DECISIONS.md`. `RISKS.md` has no row, so that need stays open until the owner writes one. Each creation is one `files` line of the record and shows in the audit export.
Step 6 came with MP11: "Add items" waits until the required needs are met.

**What the gate can do.** It holds back what the app itself creates and hands to an agent. It cannot stop someone, or an agent, from
writing a row into `ROADMAP.md` directly. Such a row shows "started before the project was ready".

## 6. Onboarding a project that is under way

**Sees.** "Is this project ready?" on the project page, under Safety: the same list, checked against what is there now, with a count of
what is missing on the project's card. It works for every project the app lists, and reads only.

- **Found** by the existing readers: trackers, Toolchain, Guardrails, the manifest and the record.
- **Asked** as the survey of section 4, for what cannot be read. Answers that the files already give are filled in and only confirmed.
- **Corrected** in three ways: a missing file that the app drafts and the owner has written; a GitHub setting that the owner changes; or work for an
  agent, such as "add tests for the login page", offered as roadmap rows to approve.
- Work in progress goes on. Missing needs hold back new items only, and the owner can set that aside per project.

**As built (GS1).** Safety, Readiness. A scan reads the files' part, so the card can count what is missing; the page adds GitHub's part while "GitHub PRs"
is on. Only required needs that the files show to be missing are counted on the card, so not an unprotected branch. What only an answer can meet is
"not checked" until it is given: the kind of app, the data it keeps and where secrets are kept. Secrets are "missing" when a file such as `.env` is committed or not
covered by `.gitignore`. A design document is told from its headings, and tests from a workflow that runs on pull requests and mentions them.
What only a repository on GitHub can have is left out for others.

**As built (GS5).** "Fill the gaps" in Readiness sorts what is missing in three. *Files*: the owner picks from those that are not there and answers only what they
need; preview, checks and writing are those of GS4, after one more question: write them into the folder? It says that the app does not commit or push, and, for a project with a remote and a commit, that a pull request is usually needed. `DESIGN.md`, `DECISIONS.md` and `AGENTS.md` say what was decided, so they need every
question answered; the others do not. The rules name only files that are there or picked, point to older rules such as `CLAUDE.md`, and leave the
build commands open. A roadmap is offered only where no work items were found. `.agentic/project.toml` is not offered: it says which files are read, and the app has
a draft of it that goes by what is there. *Only you*: GitHub's settings with their steps, programs to install, a licence. *Work for an agent*: fixed
texts to copy into the roadmap or, since MP11, to add from the app. A file that exists but falls short, such as a design document without a heading, becomes work, not a draft. What is "not checked" is not
offered.
Changed 2026-12-30: a *required* need that is "not checked" is listed first, apart, with a button that opens its question, because it holds back new items too.

**As built (the hold, with MP11).** "Add items" waits for every required need that is missing or not checked. An unprotected or unread default branch is judged as over MCP: only when
GitHub said that it is not protected. A project that has work items can set the hold aside with a reason, kept in the record as `newItems` and taken back in the same place; one without items
cannot. Changing the state or priority of an item is never held back. An item in progress in a project with something required missing shows "Started before the project was ready".

## 7. Over MCP

The MCP server is read-only but for project drafts, suggested survey answers and proposed decisions and risks ([companion.md, section 14](companion.md#14-ca9-proposed-decisions-and-risks)), and stays unable to write into a repository.

| Tool | Does | Writes |
|---|---|---|
| `get_project_needs` | The list for a project or for a new one: each need, its state, the question, the choices and why it matters, and the disclaimer | nothing |
| `draft_project` | Starts a draft with a name | a draft in the app's data folder |
| `suggest_answer` | One answer to one question, from the choices or as text | the draft |
| `suggest_items` | Work items for the draft. Refused, with the list of what is missing, until the required needs are met | the draft |

- **An AI suggests, the owner decides.** Every suggestion waits in the app under "Needs you". Only a click there confirms an answer,
  accepts the disclaimer or creates files. The AI can ask the owner the same questions in its own chat, and is told to.
- The tools that write a draft are off until the owner turns on "Let connected AI tools draft projects".
- Text from an AI is data: cleaned, capped in length, shown as text and never run. A draft names no folder: the owner picks it.
- At most 20 open drafts and 200 items in one; an untouched draft is offered for deletion after 30 days.
- For a private or unknown repository the answers follow the existing share switch.

**As built (GS3).** `get_project_needs`, from `project_needs.rs` in `project-core`. With a project's name it gives the needs that apply with their state,
and only the questions that are still open; without one, every need and question. It asks GitHub nothing, so branch protection and
alerts are "not checked" there, and it says so. For a repository whose text is withheld, file and tool names, answers and set-asides
are left out: the list is the one for a project where nothing was answered, and it says that the owner may have answered. Nothing is answered over MCP: the owner answers in the app, and since GS12 an AI can only suggest.

**As built (GS6).** `ai_drafts.rs` in `project-core` keeps the drafts in `project-drafts.json` and the switch in `project-drafts-allowed.json`, both in the app's
data folder. The switch and the drafts are under Projects, "AI drafts"; Home shows one line while something waits. "Review" is "New project" with the
suggestions filled in and marked as an AI's: the owner still picks the folder, accepts the notice, saves each answer and sees each file.

- `suggest_answer` also takes the page about the project: purpose, users, what it will not do, and goals. What is refused as an answer in the app is refused
  as a suggestion, and so is a question that the suggestions so far do not raise.
- "Required needs are met" can only be read from a folder, so `suggest_items` works once the owner created the project from the draft. It reads the needs that
  the owner cannot set aside. Branch protection is not asked for over MCP: the answer says that it was not checked.
- When the chosen folder already has every file, "Use this project for the draft" marks the draft as used without creating anything.
- Characters that show nothing are taken out of an AI's text, so the owner approves only what they can see.
- Accepted items are copied by the owner, or added to the project made from the draft with "Add items", which shows the change first.
- All 20 drafts count, also those that became a project, until the owner deletes them. The tools learn what is still open and whether the project was created, never which suggestions the owner took or changed.

**A project that is under way (GS12, asked for by the owner on 2026-12-30).** `suggest_answer` with `project` and `why` instead of `draft` saves a
suggested answer to one survey question of a listed project, in `survey-suggestions.json` in the app's data folder, under a switch of its own
("Let connected AI tools suggest survey answers", on Safety, Readiness; off until the owner turns it on). The connected agent reads the project;
the app runs no model and reads nothing new. The reason is required and shown with the answer. The tool is refused for a repository whose text
is withheld, and for a question the owner has answered. Readiness shows the suggestions apart from the questions only the owner can answer;
one click confirms those shown, after the notice was accepted, and each is recorded as suggested by an AI. A suggestion changed since it was
shown is not confirmed. The owner approved the write exception on 2026-12-30.

## 8. Steps

| Step | What | Needs a rule change |
|---|---|---|
| GS1 | "Is this project ready?": the list and its checks, read-only, for every project | no |
| GS2 | The survey, its recorded answers and the disclaimer | no |
| GS3 | `get_project_needs` over MCP | no |
| GS4 | New project: preview and create the files | yes |
| GS5 | Onboarding fixes: drafts of missing files, steps for GitHub, rows for an agent | yes, for the files |
| GS6 | Drafts and suggestions over MCP | yes: MCP may write drafts to the app's data folder |

MP7 (goals) and MP8 (`RISKS.md`) come first, because the list uses them. Editing rows in the app (MP11) shares the rule below.

**Done when.** A new project cannot get items from the app with a required need missing. A project under way shows the same gaps in the app
and over MCP. No file that exists is changed without a preview. An AI alone can neither confirm an answer nor create a file. Someone
who has not coded before has tried it.

## 9. What the owner decides

Decided by the owner on 2026-12-24:

1. Build GS1 to GS3 first, one pull request each.
2. All nine needs marked "yes" in section 3 are required; the others stay recommended.
3. In a project under way, missing needs hold back new items made in the app. The owner can set that aside per project.

Approved by the owner later on 2026-12-24, and now in AGENTS.md: one more documented exception to the read-only rule, which also covers GS5, GS6 and MP11:

> on the owner's click, `src-tauri/src/project_files.rs` may (a) create the project files listed in `docs/specs/guided-start.md` section 5 in a
> folder the owner chose, never over an existing file, and (b) only for a project whose "Edit items" switch is on, change one row or add
> rows in one tracker file; each write shows a preview first, refuses symlinks and paths outside the project, refuses a file that changed since it was
> read, leaves every other byte as it was, is noted in the permanent record and has a test; it never commits or pushes. The MCP
> server may write project drafts, and nothing else, to the app's data folder while the owner's switch for it is on.

On 2026-12-27 the owner widened (b) to goals, what the product will not do and an item's text ([companion.md, section 9](companion.md#9-ca6-edit-direction)).
On 2026-12-28 the owner widened the last sentence to proposed decisions and risks, under a switch of their own ([section 14](companion.md#14-ca9-proposed-decisions-and-risks) there).

SECURITY.md and the README were changed to match in the pull request of GS6 (PR #152).
