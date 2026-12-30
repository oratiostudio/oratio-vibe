# Review: the project page, from setup to hand-off (UX1)

Status: **decided by the owner on 2026-12-30** (section 5). Nothing in the app has changed yet.

Read from the code on 2026-12-30 (`src/lib/projectTabs.ts`, `ProjectView.tsx` and each view). It was not tried on screen, and no
usage data exists: the app collects none. "Keep", "merge" and "drop" are judgements about overlap, not about how often a view is used.

## 1. The path today

| Step | Where it is | What gets in the way |
|---|---|---|
| Learn that questions are open | A flag on the card, Home and the project page | It leads to the survey and stops there |
| Answer the survey | Safety, Readiness | Under "Safety", although it is setup |
| Close the other gaps | Safety, Readiness, "Fill the gaps" | Nothing says what comes after |
| Add work items | Plan, Board, after "Edit items" is turned on | "Add items" waits for the required needs; that reason is told only there |
| Hand to agent | Plan, third view | Off for each project until turned on. No step leads to it from Readiness |

Two more findings:

- **A full board with nothing to hand over** is possible: an item is left out while it is blocked, waits for a held item, needs a person, or is
  named by an open pull request or agent branch. Hand to agent lists the reasons, but only after it is turned on. The page header shows a
  link only when something is ready.
- I found no readiness check in Hand to agent: a queue can be approved with required needs missing. The guided start spec (section 5) says
  the gate "holds back what the app itself creates and hands to an agent". Either the code or that sentence should change.

## 2. Every view

| Group today | View | Proposal |
|---|---|---|
| Plan | Board | Keep. First view |
| Plan | Graph | Merge into Board, as a switch between columns and graph |
| Plan | Hand to agent | Keep. Second in its group |
| Plan | Priorities | Keep |
| Plan | Milestones | Merge with Priorities: both order the same items |
| Plan | Brief | Keep. Holds what agents are told |
| Plan | Goals | Keep |
| Plan | Discovery | Keep apart from Brief: the app never sends it to an agent |
| Plan | Design review | Keep |
| Plan | Quality bar | Keep |
| Plan | Decisions and risks | Keep |
| Plan | Feedback | Keep |
| Plan | Try it | Keep |
| Plan | Release | Keep |
| Plan | Operate | Keep; show only for an app that runs a service, as the survey says |
| Plan | Look back | Keep; show only once a milestone is finished, like Milestones |
| Activity | Landed | Keep |
| Activity | Timeline | Keep |
| Safety | Readiness | Move to Define |
| Safety | Spot checks | Keep |
| Safety | Guardrails | Keep |
| Cost | Cost | Keep |
| Advanced | Toolchain | Keep |
| Advanced | Branches & PRs | Keep |
| Advanced | Worktrees | Keep |
| Advanced | Code TODOs | Keep |

Nothing is proposed for dropping: each view reads something no other one shows.

## 3. Proposed groups

The sixteen views under Plan are the problem, more than the number of views.

| Group | Views |
|---|---|
| Work | Board (with Graph), Hand to agent, Priorities (with Milestones) |
| Define | Readiness, Brief, Goals, Discovery, Design review, Quality bar, Decisions and risks |
| Check | Try it, Feedback, Release, Operate, Look back |
| Activity, Safety, Cost, Advanced | As today, Safety without Readiness |

## 4. Proposed changes to the path

1. One "Next step" line at the top of the project page: questions open, then gaps, then add items, then hand to agent. Each is a button that goes there.
2. When nothing is ready, say so in that line with the number on hold and a way to the reasons, also while Hand to agent is off.
3. Decide the gate: hold approval in Hand to agent while a required need is missing (the owner can set that aside, as for new items), or correct the spec.

## 5. What the owner decided, 2026-12-30

- The groups of section 3 and both merges (Graph inside Board, Milestones with Priorities): all of it.
- Change 1, the "Next step" line: yes. Change 2, explaining an empty queue while Hand to agent is off: not chosen.
- The gate: hold approval in Hand to agent while a required need is missing, with a set-aside per project.

Which pages of Define and Check are required, recommended or optional is in `project-setup.md`, approved later the same day.

The roadmap rows UX2 to UX4 build these. GS10 (the tab names) follows UX2.
