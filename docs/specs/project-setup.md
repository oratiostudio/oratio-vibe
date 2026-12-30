# Spec: what a project needs written down, and where it is asked (GS13)

Status: **approved by the owner on 2026-12-30, not built**. It builds on the guided start (`guided-start.md`) and on the view groups of
`project-page-flow.md` section 3.

## 1. Goal

The owner can see which pages have to be filled in, which are worth filling in and which can wait, and is asked for each thing once.

## 2. Levels

| Level | Pages | What it means |
|---|---|---|
| Required | Readiness, Brief, Goals | The required needs of the guided start. New work items wait for them, as today |
| Recommended | Discovery, Quality bar, Decisions and risks, key user flows | Flagged while blank. Can be set aside with a reason. Holds nothing back |
| Optional | Design review, Try it, Feedback, Release, Operate, Look back | Never flagged as missing. They fill up as the work goes on |

The levels are a judgment from common practice (purpose, success measures and risks before building; discovery for something others
will use), not a standard. A required need stays one that `readiness.json` marks `required`: this spec adds none.

## 3. Where the pages are

The groups decided in `project-page-flow.md` section 3 (UX2) take the pages off the single Plan tab, and each level is written out:

| Tab | Under it |
|---|---|
| Work | Board (with Graph), Hand to agent, Priorities (with Milestones) |
| Define | **Required:** Readiness, Brief, Goals. **Recommended:** Discovery, Quality bar, Decisions and risks. **Optional:** Design review |
| Check | **Optional:** Try it, Feedback, Release, Operate, Look back |

- The level is a word on the page's group, not only a colour.
- A required or recommended page that is blank says so on its button, such as "Discovery, blank". An optional one does not.
- Activity, Safety, Cost and Advanced are as `project-page-flow.md` says.

## 4. Asked once

No second wizard: the questions of "New project" and "Fill the gaps" are extended (GS7).

- They add discovery (target user, problem, evidence, riskiest assumption, cheapest way to try it), key user flows, the quality bar and
  known risks. Each answer is kept in the record and is not asked again.
- The app writes `DISCOVERY.md`, `docs/FLOWS.md`, `QUALITY.md` and `RISKS.md` from the answers, each after a preview, never over an existing
  file, with no commit and no push. A part without an answer is left out.
- A blank required or recommended page has **Fill this in**, which opens only its questions (GS8).
- Discovery answers go to no coding agent, also not over MCP. The owner writes the evidence and the riskiest assumption.
- A file that exists and falls short is not rewritten: it becomes work, or the owner edits it.

## 5. Rules

- The owner approved on 2026-12-30 that the app creates `DISCOVERY.md`, `docs/FLOWS.md` and `QUALITY.md`. `AGENTS.md` (through the list
  of `guided-start.md` section 5) gains them in the pull request that adds the write and its tests.
- Not approved here: changing a `DISCOVERY.md` that exists (step 5 of `chat-panel.md`), and an agent that reads the code to suggest
  answers (GS9).

## 6. Steps

| Step | Row | Done when |
|---|---|---|
| 1 | UX2: the groups, with the levels written out | Every view of today is reachable, each with its level, with tab tests |
| 2 | GS7: the added questions and the three files | A preview shows each file; an existing file is left alone; each refusal tested; no discovery text reaches a prompt or MCP |
| 3 | GS8: "Fill this in" and the blank flags | A blank required or recommended page says so and opens only its questions, with a test |
