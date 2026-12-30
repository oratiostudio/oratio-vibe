# Run ledger

Status: finished
Started: 2026-12-29
Progress before: n/a
Progress after: n/a

Run id: oratio-vibe-1798600763 (3 items: GS10, GS11, the move to pnpm). The earlier ledger is in git history.

| Item | Status | PR | Note |
| --- | --- | --- | --- |
| GS10 Review the Plan tab names | parked | | waits for GS8 and GS9 (owner, 2026-12-29) |
| GS11 Flag an unfinished survey | merged | #223 | merged; branch removed; not tried in the desktop app |
| Move from npm to pnpm | merged | #224 | merged; branch removed; versions unchanged; release workflow runs only on a tag, so not tried |

## Decisions asked

- 2026-12-29: GS10 says "after GS8 and GS9", both on hold. Owner: park it.
- 2026-12-29: merge policy. Owner: squash-merge each PR once checks and review pass, then clean up its branch.

## Operational checklist

- Install pnpm (https://pnpm.io/installation). In any other checkout, remove `node_modules` once, then `pnpm install`.
- Watch the next release: `release.yml` runs only on a tag, so its pnpm steps have not run (#224).
- Try the unfinished-survey flag and its button in the desktop app (#223).

## Ready for the next queue

- GS10, once GS8 and GS9 are done.
