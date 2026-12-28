# Run ledger

Status: finished
Started: 2026-12-27
Progress before: n/a
Progress after: n/a

Queue: CA1 to CA4 of `ROADMAP.md`, approved by the owner on 2026-12-27. Shared design: `docs/specs/companion.md`.

| Item | Status | PR | Note |
| --- | --- | --- | --- |
| CA1 Project brief | merged | #194 | 2 fix rounds, both for tests: a file name Windows does not allow, and an older timing-dependent watcher test |
| CA2 Done when | merged | #197 | failed the gate once and was rebuilt on the next model up; no failed checks |
| CA3 Every agent connected | merged | #195 | 1 fix round: two tests failed on Windows only |
| CA4 Guidance notes | merged | #196 | no failed checks; 3 more rounds of review fixes on who may read a private repository's notes |

## Ready for the next queue

- CA6 and CA13: the owner said yes to both on 2026-12-28 (#200). Building them is not approved.
- The lead runner shows and approves only the first two filled cells of a table row. It now refuses a row that shows no task, but `A1 — Backend` with the task in a third column, or a task with a `|` in it, still passes. It should show and approve the whole row.
- An app approval of a row whose task column has an unusual name (Goal, Epic) shows only its id and does not notice when that column changes.
- A run ledger row whose words two tracker items share names neither, so cleanup does not offer their branch on that ground.

- A single item's text stands outside the data marks in its prompt. Decide whether it should stand between them, as the brief does.
- The commands that cleanup shows for copying (`sh_quote` in `crates/project-core/src/cleanup.rs`) are not quoted for fish when a path holds a backslash before a quote. This is older than the run.

- Hold back auto-merge of the lead runner for changes to `.grok/`, as for other tools' settings (`REVIEW_PATHS` in `crates/project-runner/src/preflight.rs`).
- Decide whether Copilot's own co-author line counts as work it made. Today it counts as "involved".
- A checkout made with `git init --separate-git-dir` into another folder's `.git` is listed under that other folder (`crates/project-core/src/discover.rs`), so its own "private" is not read. Older than the run.
- `worktree_gate` in `crates/project-core/src/guidance.rs` does not see a `core.worktree` that sparse-checkout moved to `config.worktree` (low, found by the last security review of CA4).
- The lead runner (`crates/project-runner/src/approve.rs`) approves and passes on only a row's own text. A "Done when" check on another line or in a later column is not shown there, not covered by the approval and not in the job's prompt.
- Test helpers outside `crates/project-core` that write a program and run it have the weakness that #199 removed there.

## Review results

- CA1: security review without a high or medium finding. Final code review: 4 defects fixed, then 8 of 9 findings on the fixes; declined: `%NAME%` in the name of a lead-prompt file on Windows, because replacing it breaks the path.

- CA3: security review without a high or medium finding. Final code review: 2 defects fixed. Declined: branch prefixes for Grok and Antigravity, none is documented.
- CA4: an independent security review found one medium issue (a worktree of a bare repository could open private notes), fixed. The code reviews' findings are fixed. Declined: the notes page waits for the GitHub visibility lookup; a half-typed note is lost on a change of tab; a note on a row without an id leaves the item's page when the row's text changes.
- CA2: the first version failed the gate with ten code review and two security findings. The new version: an independent security review found one medium issue (a title could change without the approval noticing), fixed; the code reviews' findings are fixed. The last fixes had no further review round before the merge. One made afterwards found seven bugs and three low security issues, fixed in #201.
- #201: four rounds of code and security review, none with a high or medium security finding. Declined: an approved job waits for the owner when a later cell is filled in a row that shows only an id and its check, because the task may stand there; an unusual task column does not name a row (the owner chose the strict rule).

## Cleanup

- CA1: branch and worktree removed. The tree of main equalled the branch's last commit.
- CA3: branch and worktree removed. The tree of main equalled the branch's last commit.
- CA4: branch and worktree removed. The tree of main equalled the branch's last commit.
- CA2: branch and worktree removed. The tree of main equalled the branch's last commit.
- Fix of the test programs (#199): branch and worktree removed. The tree of main equalled the branch's last commit.

## Decisions asked

- After #197 an older test failed on main (Ubuntu): a test program that another test's process still held open ("Text file busy", seen here, inferred for the check). The owner chose on 2026-12-28 to merge the fix (#199) and then this tracker change.
- After the late review of "Done when" the owner chose on 2026-12-28 to fix all findings before trying it (#201).

## Operational checklist

- On a Mac: start one item of a project with a full brief (CA1).
- On Windows: start one item with a tool installed as a `.cmd` file (CA1).
- Start one item with Copilot, Grok Build and Antigravity, signed in, and run the MCP setup command of each tool in use (CA3).
- In the desktop app: write a note on a project and one on an item, and check that both are in the previews (CA4).
- In the desktop app: add an item with a "Done when" and look at the preview of its prompt (CA2).

## Notes

- `queue/first-run` is not a leftover: it holds the guide for the lead runner's first real run.
