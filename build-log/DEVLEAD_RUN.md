# Run ledger

Status: finished
Started: 2026-12-28
Progress before: n/a
Progress after: n/a

Run id: oratio-vibe-1798451782 (14 items: C10, CA5 to CA17). The CA1 to CA4 ledger is in git history.

| Item | Status | PR | Note |
| --- | --- | --- | --- |
| C10 Show, approve and pass on the whole row | merged | #203 | merged; branch and worktree removed |
| CA5 Discovery page | merged | #204 | merged; branches and worktree removed |
| CA6 Edit direction | merged | #205 | merged; branches and worktree removed; AGENTS.md exception widened as decided |
| CA7 Priorities and first version | merged | #207 | merged; branches and worktree removed; not tried in the desktop app |
| CA8 Design review | merged | #208 | merged; not tried in the desktop app; one test added by the lead after review |
| CA9 Agent-proposed decisions and risks | merged | #211 | merged (option A); one CodeQL finding fixed; not tried in the desktop app |
| CA10 Quality bar | merged | #209 | merged; check wording not reviewed by a specialist; not tried in the desktop app |
| CA11 Try it | merged | #210 | merged; not tried in the desktop app |
| CA12 Release page | merged | #212 | merged; not tried in the desktop app |
| CA13 Cloud agents and fresh view | merged | #213 | merged; AGENTS.md gained the click-only fetch sentence; button not tried in the desktop app |
| CA14 Feedback inbox | merged | #214 | merged; one CodeQL finding fixed; not tried in the desktop app |
| CA15 Goal results | merged | #215 | merged; not tried in the desktop app |
| CA16 Operate checklist | merged | #216 | merged; owner to read the nine lines; not tried in the desktop app |
| CA17 Look back | merged | #217 | merged; rules are copied into AGENTS.md by hand; not tried in the desktop app |

## Decisions asked

- 2026-12-28: merge policy (`prompts/dev-lead.md` says no merge, project instructions say merge). Owner chose A: squash-merge each PR once checks and both reviews pass, then clean up branch and worktree.

- 2026-12-28: CA7 overlaps the unmerged #203 to #205; asked whether to wait for their merge or build on top.

- 2026-12-28: CA9 needs the MCP write exception widened; asked A (save proposals, copy the row; recommended), B (also add to file) or C (skip).
- 2026-12-29: CA17, how a new rule reaches AGENTS.md: A (copy by hand, recommended) or B (append on click, widens the write exception). A was built; no answer by the end of the run.

## Review results

Each unit had code and security reviews; findings fixed or declined are in each PR body. Every merged PR had all checks passing.

## Cleanup

The branches and worktrees of all 14 units were removed after their merge.

## Operational checklist

- Try in the desktop app: the whole-row approval, the Discovery page, each kind of edit from CA6, Plan, Priorities (CA7), Plan, Design review (CA8), Plan, Quality bar (CA10), Plan, Try it (CA11), Plan, Release (CA12), Plan, Feedback (CA14), Plan, Goals results (CA15), Plan, Operate and the wording of its nine lines (CA16), Plan, Look back (CA17), the Fetch from GitHub button on a private repository and on Windows (CA13), and the proposals switch with Copy row and Discard (CA9). Rows that already had goal, value or effort marks need approving again.

## Ready for the next queue
- C10: the lead runner does not see blockers written in a third cell after two wordy cells.
- C10: a list after a blank line below a "Done when:" line with no colon is not part of the check, and nothing warns about it.
- C10: the app can lose the link between a runner branch and a row with fewer than two plain words in its first two cells.
- CA17: append a rule to AGENTS.md on click, if the owner chooses B.
