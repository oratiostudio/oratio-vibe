# Run ledger

Status: running
Started: 2026-12-27
Progress before: n/a
Progress after: n/a

Queue: CA1 to CA4 of `ROADMAP.md`, approved by the owner on 2026-12-27. Shared design: `docs/specs/companion.md`.

| Item | Status | PR | Note |
| --- | --- | --- | --- |
| CA1 Project brief | in review | #194 | gate and reviews clean, waiting for the checks |
| CA2 Done when | queued | | after CA1 |
| CA3 Every agent connected | building | | beside CA1 |
| CA4 Guidance notes | queued | | after CA1 |

## Ready for the next queue

- CA6 and CA13 wait for the owner's decision.

- A single item's text stands outside the data marks in its prompt. Decide whether it should stand between them, as the brief does.
- The commands that cleanup shows for copying (`sh_quote` in `crates/project-core/src/cleanup.rs`) are not quoted for fish when a path holds a backslash before a quote. This is older than the run.

## Review results

- CA1: security review without a high or medium finding. Final code review: 4 defects fixed, then 8 of 9 findings on the fixes; declined: `%NAME%` in the name of a lead-prompt file on Windows, because replacing it breaks the path.

## Decisions asked

- None.

## Operational checklist

- On a Mac: start one item of a project with a full brief (CA1).
- On Windows: start one item with a tool installed as a `.cmd` file (CA1).

## Notes

- `queue/first-run` is not a leftover: it holds the guide for the lead runner's first real run.
