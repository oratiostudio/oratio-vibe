# Run ledger

Status: finished
Started: 2026-12-30
Progress before: n/a
Progress after: n/a

Run id: oratio-vibe-1798626053 (5 items). The earlier ledger is in git history.

| Item | Status | PR | Note |
| --- | --- | --- | --- |
| GS10 Review the Plan tab names | parked | | waits for GS8 and GS9 (owner decided again on 2026-12-30) |
| GS12 Agent-led readiness survey | merged | #232 | not tried in the desktop app |
| UX1 Review the project page flow and Plan views | merged | #233 | owner decided on 2026-12-30; rows UX2 to UX4 added |
| DA1 Audit the data the app collects | merged | #234 | gaps G1 to G11 in docs/DATA_AUDIT.md |
| CH1 Chat window in the app | in review | #235 | Claude Code only; the owner tried it; boxes on Home and project pages added |

## Decisions asked

- GS10: park again, or rename now. Decided: park.
- GS12: widen the MCP write exception in `AGENTS.md` to suggested survey answers. Decided: approved.
- UX1: groups and both merges; a Next step line; hold approval while a required need is missing.
- CH1: what the Home chat sees. Decided: only turned-on projects.
- CH1: build on the GS12 branch or wait. Decided: build on it.
- CH1: the rule for its model call (one run per message, no tools, no MCP servers, no saved session, time limit, empty folder, project facts and chat only, applied only on a click, no spending limit). Decided: approved, Claude Code first; another tool only where it can be run here and its tools confirmed off.

## Operational checklist

- Try CH1 in the desktop app with Claude Code: open a project, "Ask about it", turn it on.
- Do not build an installer after `pnpm run mock` without removing `public/mock/` (audit gap G2).
- Try GS12 in the desktop app with a connected AI tool: turn the switch on under Safety, Readiness.

## Ready for the next queue

- GS10, after UX2.
- UX2, UX3, UX4.
- The data audit gaps, G1 and G2 first.
- CH1 with other AI tools.
