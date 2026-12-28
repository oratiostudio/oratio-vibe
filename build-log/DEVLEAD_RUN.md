# Run ledger

Status: running
Started: 2026-12-27
Progress before: n/a
Progress after: n/a

Queue: CA1 to CA4 of `ROADMAP.md`, approved by the owner on 2026-12-27. Shared design: `docs/specs/companion.md`.

| Item | Status | PR | Note |
| --- | --- | --- | --- |
| CA1 Project brief | merged | #194 | 2 fix rounds, both for tests: a file name Windows does not allow, and an older timing-dependent watcher test |
| CA2 Done when | building | | |
| CA3 Every agent connected | in review | #195 | gate and reviews clean, waiting for the checks |
| CA4 Guidance notes | building | | |

## Ready for the next queue

- CA6 and CA13 wait for the owner's decision.

- A single item's text stands outside the data marks in its prompt. Decide whether it should stand between them, as the brief does.
- The commands that cleanup shows for copying (`sh_quote` in `crates/project-core/src/cleanup.rs`) are not quoted for fish when a path holds a backslash before a quote. This is older than the run.

- Hold back auto-merge of the lead runner for changes to `.grok/`, as for other tools' settings (`REVIEW_PATHS` in `crates/project-runner/src/preflight.rs`).
- Decide whether Copilot's own co-author line counts as work it made. Today it counts as "involved".

## Review results

- CA1: security review without a high or medium finding. Final code review: 4 defects fixed, then 8 of 9 findings on the fixes; declined: `%NAME%` in the name of a lead-prompt file on Windows, because replacing it breaks the path.

- CA3: security review without a high or medium finding. Final code review: 2 defects fixed. Declined: branch prefixes for Grok and Antigravity, none is documented.

## Cleanup

- CA1: branch and worktree removed. The tree of main equalled the branch's last commit.

## Decisions asked

- None.

## Operational checklist

- On a Mac: start one item of a project with a full brief (CA1).
- On Windows: start one item with a tool installed as a `.cmd` file (CA1).
- Start one item with Copilot, Grok Build and Antigravity, signed in, and run the MCP setup command of each tool in use (CA3).

## Notes

- `queue/first-run` is not a leftover: it holds the guide for the lead runner's first real run.
