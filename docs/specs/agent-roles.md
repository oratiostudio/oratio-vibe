# Spec: agent roles, review loops and flows

Status: in progress. The owner approved AR1 to AR4 on 2026-12-24, with the answers in section 9. AR1 is this spec. AR5 to AR13 are not
approved: nothing of them is built before the owner says so.

## 1. Goal

An approved item goes to a builder. GitHub's checks run on what it pushed. A code reviewer and a security reviewer read the change, and a
UX reviewer when screens changed. What must be fixed goes back to the builder. When everything is clear, the owner merges.

The runner ([lead-runner.md](lead-runner.md)) has most of the parts for the first half: approval by hash, a worktree per job, limits, stops,
an audit log. When this was written no command started it (AR2 adds one), and it has never met a real agent or real GitHub. So the first stage proves one builder on a
test repository, and the owner chooses the rest after seeing it.

## 2. Non-goals

- The runner never merges, and no reviewer's word replaces the owner's.
- No AI decides what happens next. Fixed rules read a review's result.
- No promise that reviewed code is right or safe. The app says "no must-fix findings".
- Not planned here: a canvas to draw flows, reviewers working at the same time, a second vendor's reviewer, templates for cloud or
  video. Templates for 2D and 3D assets are a later stage, not approved to build (section 10).

## 3. What exists today

Checked against main at commit c5170e9, before AR2 and AR3.

- `merge_loop.rs` launches a builder, pushes, opens a pull request and starts a further turn for a failing required check or for the review
  comments of an account the owner named. The `project-runner` binary has no command that runs it.
- What the loop needs from the owner beside `runner.json` (name and email for commits, model, time limits, the acknowledgement that jobs are
  not contained) is a `Config` that only tests fill in.
- A further turn for a check is given the names of the failed checks and nothing else. A job gets one such turn; a second failure
  needs a decision. A job gets at most four further turns, but only the ones for review comments are held to that.
- The runner's `gh` reads give up on an answer over 2 MB, so a long log cannot be read with them as they are.
- `serve` and a second runner cannot run at once: the local socket has a lock.
- A pass blocks while an agent works, so one agent works at a time.

## 4. Roles

| Role | Reads | May change | Sends work back when | Starts with |
|---|---|---|---|---|
| Builder | The item, the project, the findings | Files in its own copy | never | Sonnet |
| Checks | The pushed version | nothing | a required check fails | no AI |
| Code reviewer | The change and the code around it | nothing | a bug, a missing or weakened test, a broken project rule | Sonnet |
| Security reviewer | The same | nothing | a hole, a secret, unsafe input, a risky new package | Sonnet |
| UX reviewer | Screenshots before and after, screen code | nothing | something is broken or unreadable on screen | Sonnet |
| Owner | Everything above | merges | comments or decides | |

Rules of the loop, for AR8 and AR9:

- Each review is a new session that sees the item, the change and the project's rules from the default branch, never the builder's reasoning.
- "Must fix" sends work back. "Worth a look" waits for the owner. A missing or garbled answer never counts as clear.
- Code and security both finish before anything goes back. A new push cancels every earlier clear.
- The builder answers each finding with "fixed" or "disagree, because". If the reviewer insists, the owner decides.
- It ends: a limit on rounds, a limit on further turns, and the job's token, dollar, message and time limits.

## 5. Flows

A flow is a saved file (AR7): nodes with a kind, a tool, a model, instructions, limits and what they come after. The checks, the limit on rounds
and the owner's approval before a merge are locked. A flow without them, with a circle or with an unknown word is refused as a whole. Saving
makes a new version, and a job keeps the version it was approved with.

The graph (AO6) keeps its five steps. Roles are shown one level down, on the piece and in its panel.

## 6. Steps

Each step is one pull request, with tests, and corrects the sentences in the documents that it makes untrue.

| Step | What | Done when |
|---|---|---|
| AR1 | This spec and its roadmap rows | The app reads the rows with their dependencies |
| AR2 | `project-runner run` | It works through approved items until it is stopped |
| AR3 | The builder gets the error text of a failed check | A failed test's own message reaches the builder. A log that cannot be read says so |
| AR4 | First real run on a test repository | One item merged by the owner, one failed check repaired, one job stopped halfway, all in the audit log |
| AR5 | Private repositories: the runner signs in as a GitHub App | A job longer than an hour finishes on a private repository |
| AR6 | Runner settings and a Start button in the app | The file written is the text the owner confirmed. The app never starts the runner by itself |
| AR7 | Flows as saved files, with "Single builder" built in | Changing a flow never changes an approved job |
| AR8 | A read-only reviewer | A reviewer told to edit a file cannot. An answer in the wrong form counts as "no review" |
| AR9 | The review loop | Every path ends in the owner's approval or decision. A restart repeats nothing |
| AR10 | Roles on the graph | Every state has a word beside its colour. Hide private masks findings |
| AR11 | A template picker and node settings | A newcomer starts a job without opening a node. Locked nodes cannot be removed |
| AR12 | Screenshots of every change (where they are made: section 9) | Two runs of the same version give the same pictures |
| AR13 | The UX reviewer | It runs only when screen files changed. Missing pictures count as "no review" |

### AR2: the start command

- `project-runner run` runs passes of the merge loop until Ctrl-C and answers the app from the same program. It takes the place of
  `serve`, which stays for answering without working. Two of them, or one of each, cannot run at once.
- New in `runner.json`, all in one optional `run` part: the name and email for commits, the model, the longest turn, and the owner's
  acknowledgement that jobs are not contained. Without that part, or without the acknowledgement, `run` starts nothing and says what is missing.
- Ctrl-C and the global stop end a running turn and park its job. A job is never left looking busy.
- It still launches only items the owner approved, in listed repositories that pass the check.

### AR3: why a check failed

- For a failed required check that is a GitHub Actions job, the runner reads the end of the job's log with its own token and gives it to the builder
  with the check's name. It is data between marks, cleaned of hidden characters and colour codes, and capped. It is never stored.
- Reading a log needs one more read permission on the token, for Actions. The README's token advice changes in the same pull request.
- A log that is missing, refused or from another app says so in its place. The turn starts all the same.
- One further turn for each pushed version whose checks fail, instead of one for the whole job. A turn that changes nothing still
  needs a decision, and the four further turns in all now hold for these as well.
- The log is text from whatever ran in the job, such as the agent's code or a dependency. It can hold instructions. The builder has no command line and no token, and the owner still merges.

### AR4: the first real run

By hand, on a public test repository with made-up code, with a written record in the pull request. It confirms or corrects what is marked as not
tried against a real tool: the permissions the token needs, Claude Code's options, and what a job costs. The owner sets up the
repository, its rule and the token.

## 7. Safety

| Risk | What stops it |
|---|---|
| A reviewer changes code | No edit tool, no command line, and a copy that is never pushed and is checked afterwards |
| Text in the code or a log tells an agent what to do | It is handed over as data, and the runner decides by fixed rules. This lowers the risk and does not remove it, so the owner still merges |
| The builder edits the rules its reviewer follows | Reviewers get the rules from the default branch. Changes to rules, prompts or checks are flagged to the owner |
| A loop burns money | Rounds, further turns and the job's limits. Usage arrives after it is spent, so a limit can be passed slightly |
| Findings leak | They are kept in the app's data folder, follow Hide private and are deleted with the job. Whether they also go to the pull request is open (section 9) |

What stays open: the builder is held by Claude Code's own file permissions, not by the operating system. The rule on the default branch is
the barrier. Auto-merge stays as it is: these reviewers run under the same runner as the builder, so they are not the independent
review it requires.

## 8. Rule changes

AR1 to AR4 need no new permission in AGENTS.md. They only correct sentences that become untrue, such as "No command starts the merge loop". Every other
step that needs a change to AGENTS.md or SECURITY.md (AR6 and AR8 as planned) brings its wording to the owner first.

Two other specs say today that review happens in the coding agent's own job ([lead-runner.md](lead-runner.md), section 2) and that there is no second
review agent ([managed-program.md](managed-program.md), sections 2 and 10). AR8 and AR9 would change that, so their new wording is part of what the owner
approves with those steps. A reviewer never replaces a spot check, which is a person's verdict.

## 9. What the owner decides

Decided on 2026-12-24:

1. What to build first: AR1 to AR4, then choose the rest after seeing it.
2. When: after AO14, with the tool, model and step of each agent turn saved first.
3. How the builder tests its work: GitHub runs the tests and the builder gets the error text. No container, and no command line for the builder.

Open, each before the step that needs it:

4. Whether to build each of AR5 to AR13.
5. How the runner is switched on: from the app after confirming the exact text of its settings file, or by hand as today (before AR6).
6. Where flows are saved: the app's data folder, or each project's repository (before AR7).
7. Where reviewers' findings go: only the app, or also a comment on the pull request (before AR8).
8. How the UX reviewer sees the app: screenshots made on GitHub's machines, a container on this computer, or no UX agent (before AR12).
9. Whether and when to build a canvas.
10. Whether and when to build the templates for 2D and 3D assets (section 10).

## 10. Later: 2D and 3D assets

Not approved to build, and without step numbers. The owner asked on 2026-12-24 for this workflow to be written down as a template. Building it can be decided on only after AR1 to AR4 work
with a real agent. Until then it is a guide for work done by hand.

### Which way an asset goes

| What is made | Route |
|---|---|
| 2D: sprites, backgrounds, UI | Krita, then PNG with transparency, then Godot or Unreal |
| 3D from logos, icons, text and flat shapes | Krita, then Inkscape (Trace Bitmap), then SVG, then Blender |
| 3D characters, props and environments | Krita for the concept art, then Blender with that art as a reference image, to model or sculpt |
| Surface detail such as skin, wood and metal | UV unwrap in Blender, then paint in Krita or Blender, then PNG textures |

- The `.kra` file stays the master of a drawing, and the `.blend` file that of a model. Exports are made from them again, never edited.
- Inkscape turns pixels into flat outlines and adds no depth. Tracing painted or shaded art gives messy curves with far too many points. A logo or
  icon is best drawn in Inkscape from the start, without the trace.

### Which file goes into the engine

| | Godot | Unreal |
|---|---|---|
| 2D | PNG or SVG. An SVG becomes pixels at import, and text in it is not drawn | PNG, with the Paper2D plugin for sprites |
| 3D | glTF (`.glb`), which Godot's manual recommends. `.blend` works only where Blender is installed, for everyone on the team | FBX is the safest choice. glTF also works |

Godot fits 2D and smaller 3D games: it is lighter and its 2D tools are stronger. Unreal fits high-end, realistic 3D.

### What to check before the export

- Scale and rotation are applied in Blender.
- Curves from an SVG are converted to a mesh, and the geometry is cleaned up. The import brings in shapes, and plain fill colours as materials, but no gradients or text.
- Complex materials are baked to image textures. The glTF export keeps only the materials it knows, not free node setups.
- The PNG still has its transparency.

### The template: "2D or 3D asset"

The owner asked for this workflow as a template. In the terms of section 5 it is one flow that comes with the app, once saved flows (AR7) exist:

| # | Node | Who | Comes after | Goes on when |
|---|---|---|---|---|
| 1 | Choose | Owner | the approved item | The kind of asset and the engine are picked. They set the route and the file format |
| 2 | Make | A person, in Krita, Inkscape or Blender. The builder, where a model can be described by a Blender script | 1 | The master file, or the script, is in the job's branch |
| 3 | Export | A fixed command in a sandbox, without a window | 2 | The engine's format is written |
| 4 | Checks (locked) | The required checks of section 4 on the pushed version, with one for the asset. No AI | 3 | They pass. The one for the asset: the file opens, and passes the list above and the item's limits, such as size and number of polygons |
| 5 | Preview | A fixed command: the asset loaded in the engine | 4 | Pictures from set angles exist |
| 6 | Review the scripts | Code reviewer, then security reviewer | 5 | Neither has a must-fix finding. Left out when the change has no script |
| 7 | Approve (locked) | Owner | 6 | The owner has judged the look, and merges |

- A failed check, a must-fix finding or a "no" to the look goes back to node 2. The limit on rounds is locked, as in every flow.
- No AI judges the look.
- The export runs a script before anyone has reviewed it, so the sandbox is not optional.
- When a person makes the asset, as for all 2D art, the job waits at node 2 and uses no agent. The wait, giving the person the job's branch and taking their files back
  are new work: today that branch is in the runner's own copy, where only an agent works.

It needs first:

- A sandbox. A Blender script can do whatever the account that runs it can do. It would run on GitHub's machines with no secret, or in a container.
- Saved flows (AR7), the read-only reviewers and their loop (AR8, AR9) and the template picker (AR11).
- New wording in AGENTS.md, brought to the owner first (section 8): the runner may not run an export or a preview today, commit what they make, or take a
  person's files into a job.
- A place for large files, such as Git LFS, set up before the first commit of one. Masters, models and textures do not belong in plain git.

What was looked up on 2026-12-24, and not tried: Krita, Inkscape and Blender each document a way to run without a window. Whether Krita's export
from the command line keeps transparency is not written there. Epic's manual calls FBX support in its newer importer experimental; the older one still reads FBX.

A project can already say which tools it needs, with `[[tools]]` in its manifest (README). The Toolchain view then shows whether each was found.
