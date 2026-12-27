# Run ledger

Status: finished
Started: 2026-12-20
Progress before: n/a
Progress after: n/a

Queue: runs/project-explorer-1797795022.md in the app's data folder (22 items; items 15-22 are the spec phases covering the same work as items 1-14, ticked in the same PRs).

| Item | Status | PR | Note |
| --- | --- | --- | --- |
| [i52] Read a committed project manifest (spec 4) | merged | #57 | also ticked i81 |
| [i53] Org view across repositories (spec 5) | merged | #58 | branch queue/org-view; auto-merge and auto-fix on (owner asked); also ticks i82. Age on Needs you rows not built (no date source): follow-up |
| [i54] Cross-repo links (spec 4.3) | merged | #59 | i83 was part-ticked until the map landed |
| [i55] Cross-repo Mermaid map (spec 7) | merged | #60 | also ticked i83 |
| [i56] Org-level MCP tools and CLI (spec 8.1) | merged | #68 | branch queue/org-mcp-tools; four tools and `org`/`deps` commands; private text withheld always until the per-repository switch (i58); age not built (no date source) |
| [i57] MCP instructions, annotations, refs, paging (spec 8.2) | merged | #69 | branch queue/mcp-server-ux; added get_item (hash or row id), cursor/fields/refresh, scannedAt, closest names; list tools now return a paged object |
| [i58] Withhold private item text (spec 8.3) | merged | #74 | branch queue/withhold-private-text; per-repository share switch on Run tab; unknown visibility treated as private (i91 open); Run-tab toggle not clicked through |
| [i59] AGENTS.md (spec 10) | merged | #70 | branch queue/agents-md; AGENTS.md holds the rules, CLAUDE.md imports it; cargo fmt --check fails on untouched files (pre-existing) |
| [i60] Adopter snippet and manifest starter (spec 10) | merged | #71 | branch queue/adopter-snippet; Adopter kit on the project card: snippet copy/append to AGENTS.md, draft manifest copy; write in project-core documented as exception |
| [i61] Move worktree-core pin, show evidence (spec 9.1) | merged | #72 | branch queue/evidence-verdicts; pin already v0.3.1 (has evidence API), no bump; verdicts in Worktrees tab, detail and org view; advice only |
| [i62] get_cleanup_candidates (spec 9.2) | merged | #75 | branch queue/cleanup-candidates; read-only hand-off to worktree-explorer remove_worktree or delete_branch; one 20 s GitHub budget per call; gone-branch and prune get no call |
| [i63] Opt-in gh read for remote repositories (spec 6) | merged | PR #73 | app only; CLI and MCP do not read remote repos yet |
| [i64] Shared discovery code into worktree-core (spec 9.3) | parked | | waits on a worktree-explorer release that exports the shared code |
| [i65] README, SECURITY.md, CONTRIBUTING.md (spec 11) | merged | PR #76 | Docs only; covers #71 to #75 as merged |
| [i81]-[i87] Spec phases 1-7 | merged | | ticked in the spec with the matching items above |
| [i88] Spec phase 8 | parked | | waits with [i64] on a worktree-explorer release |
| A1 Spec docs/specs/lead-runner.md | merged | #77 | branch queue/runner-spec; project runner queue approved 2026-12-21 |
| [A2] Agent fingerprint survey with anonymised fixtures | merged | #79 | branch queue/agent-fingerprints |
| B1 project-core::agents classifier | merged | #81 | branch queue/agent-classifier; pure, no caller yet |
| B2 Agents view in the app and get_agents MCP tool | merged | #85 | branch queue/agents-view; not run against real GitHub or clicked through in the desktop app |
| B3 Read-only GitHub event feed with ETag polling | merged | #78 | branch queue/github-event-feed |
| B4 Product timeline | merged | #88 | branch queue/product-timeline; app view only (no MCP tool); not run against real GitHub or clicked through in the desktop app |
| C1 project-runner crate | merged | #80 | branch queue/project-runner; off by default, launches nothing |
| C1 follow-up: fence stale runners, late pull requests, approval on fix | merged | #84 | branch queue/runner-store-fencing; nothing calls recover_pr or request_fix yet |
| C2 Agent adapters | merged | #82 | branch queue/agent-adapters; nothing calls them yet; no real agent session run |
| C3 Job worktree, branch and cleanup | merged | #83 | branch queue/job-worktrees; launches nothing |
| C6 keychain credentials and protection check | merged | #86 | branch queue/runner-credentials |
| C4 Merge loop | merged | #90 | branch queue/merge-loop; the owner approved the AGENTS.md wording for its writes; nothing calls the loop; not run against real GitHub |
| C7 Auto-merge | merged | #98 | branch queue/auto-merge; the owner approved the AGENTS.md wording (turning auto-merge on and off); nothing calls the loop; not run against real GitHub |
| Format the Rust code and check it in CI | merged | #87 | branch queue/format; cargo fmt default style, formatting only; check runs on the Linux Rust job |
| D1 App to runner link over a local socket | merged | #89 | branch queue/runner-socket; status only when merged, the controls came with D3; Windows pipe built and tested by CI only |
| D2 Live tab | merged | #91 | branch queue/live-tab; the merge loop (#90) calls feed::run_recorded, but no command runs the loop yet; not run against real GitHub or clicked through in the desktop app |
| C5 Job limits and global stop | merged | #93 | branch queue/job-limits; limits in runner.json, `project-runner stop`/`resume`; no real agent run; settings screen not built |
| D4 Runner usage in cost, forecast and programme views | merged | #92 | branch queue/runner-costs; the merge loop (#90) records usage through C5, but no command runs it yet; not clicked through in the desktop app |
| C8 Codex adapter | merged | #94 | branch queue/codex-adapter; fake codex only, no Codex installed so the real CLI is unverified; the merge loop (#90) refuses it |
| C9 Generic ACP adapter | merged | #97 | branch queue/acp-adapter; fake agent only, so no real ACP agent is verified; the merge loop refuses it (no tool allowlist) |
| D3 Runner start, pause and stop controls and audit log | merged | #95 | branch queue/runner-controls; starts no agent; approve-queue not built (follow-up); not clicked through in the desktop app |
| E1 Docs for the GitHub Actions mode | merged | #96 | branch queue/actions-docs; docs and an example workflow under docs/; shell steps tried locally with a fake gh; never run on GitHub |
| E2 README, SECURITY.md and CONTRIBUTING.md for the runner | merged | #99 | branch queue/runner-docs; docs and ledger only |
| U1 Home leads with Needs you across all projects | merged | #101 | branch queue/home-needs-you; one review, its fixes not reviewed again; not checked on screen |
| U7 Plain-words pass over user-facing UI text | merged | #102 | branch queue/plain-words; one review, its follow-up commit not reviewed again; not checked on screen |
| R1 Approve a runner job from the app and the command line | merged | #103 | branch queue/runner-approve; one review, its fixes not reviewed again; not run against real GitHub or looked at in a running app |
| Rename to Oratio Vibe and command centre layout | merged | #104 | branch queue/command-centre; reviews by commit, their fixes mostly not reviewed again; desktop app not checked on screen |
| Use the new repository name in the verify commands | merged | #105 | branch queue/repo-name; docs only, read over by hand; no separate review |
| MP1 Landed view | merged | #106 | what reached the default branch, with checks, reviews, linked items and attention flags; row added after the merge |
| Managed program spec and MP roadmap rows | merged | #107 | branch queue/managed-program-spec; docs only, docs/specs/managed-program.md; one review by an AI agent, its fixes not reviewed again |
| MP2 Permanent record and audit export | merged | #108 | branch queue/permanent-record; also shows cancelled checks as cancelled; Windows not compiled here; not looked at in a running app; two rounds of AI review, the second round's fixes not reviewed again |
| MP12 (part) project page tabs grouped | merged | #109 | branch queue/project-tabs, cut from queue/permanent-record; brought forward by the owner; Safety tab, sidebar and hiding Live remain; not looked at in the running app; two AI reviews, fixes not reviewed again; #108 merged, so the PR is against main; also carries, at the owner's request, Home's filter buttons replaced by a Show menu and status pills on the cards, and an Organization page of totals and repositories, and separate Program and Projects pages in the sidebar (looked at in the browser with sample data; one AI review of the pages, its fixes not reviewed again) |
| Read cache (asked for by the owner) | merged | #110 | branch queue/read-cache, cut from queue/project-tabs (PR #109); not looked at in the running app, speed not measured again; reviewed by two AI reviewers, the fixes not reviewed again |
| MP3 Spot checks | merged | #111 | branch queue/spot-checks; 10% sample, decided by the owner on 2026-12-23; seen in a browser with made-up data; the owner switched the first version on in the app for one project, but no verdict was given on real data; Windows not compiled here; four rounds of AI review, the last found nothing |
| AO1 Always-on spec and roadmap rows | merged | #112 | branch queue/always-on-spec; docs, and a fix to how dependencies are read; AO1 to AO8 approved by the owner on 2026-12-23, AO9 to AO16 not |
| AO2 Local changes show by themselves | merged | #113 | branch queue/local-watch; new crate project-watch, settings file, approval re-reads the rows |
| AO3 GitHub changes show by themselves | merged | #114 | branch queue/github-watch; checks, default branch, saved state per repository, one wait for all repositories |
| AO4 Sessions and runner jobs on Home and project cards | merged | #115 | branch queue/live-sessions; one list for all projects every 15 seconds; runner jobs not tried in the running app |
| AO6 Live graph for a project | merged | #116 | branch queue/live-graph; built before AO5, which waits for a decision on its package; two rounds of AI review, the last one-line fix not reviewed; runner jobs not tried in the running app |
| AO7 Step panel | merged | #117 | branch queue/graph-panel; two rounds of AI review, the last text fix not reviewed; not tried in the running app |
| AO8 Graph on Program | merged | #118 | branch queue/graph-program; two rounds of AI review, the last fix to what counts as fully read not reviewed again; not tried in the running app |
| AO5 The app stays on after the window closes | merged | #119 | branch queue/stay-on; owner approved the second package on 2026-12-23; tried by hand on a Mac, nobody has looked on Windows or Linux |
| AO9 Landed changes saved while the page is closed | merged | #120 | branch queue/keep-landed; approved by the owner on 2026-12-23; also fixes a gap the record named although it had been read |
| AO10 Briefing without AI | merged | #121 | branch queue/briefing; approved by the owner on 2026-12-23 |
| MP4 Guardrails card | merged | #122 | branch queue/guardrails; the runner's rules for branch protection moved into project-core, its tests unchanged; read from this repository once, as an administrator |
| AO11 Comparing the tools | merged | #123 | branch queue/compare-tools; approved by the owner on 2026-12-23; counts from the saved record, no ranking |
| AO12 What the runner keeps | merged | #124 | branch queue/runner-facts; approved by the owner on 2026-12-23; no rule change |
| AO13 Model names from usage logs | merged | #125 | branch queue/model-names; approved by the owner on 2026-12-23; the opt-in asks again |
| AO14 Tokens and results by model | merged | #126 | branch queue/by-model; approved by the owner on 2026-12-23; the last step approved, AO15 and AO16 wait for the owner |
| MP5 Launch record | merged | #128 | branch queue/launch-record; approved by the owner on 2026-12-23 |
| MP9 Status report | merged | #131 | branch queue/status-report; approved by the owner on 2026-12-23 |
| MP7 Goals | merged | #130 | branch queue/goals; approved by the owner on 2026-12-23 |
| MP8 Decisions and risks | merged | #129 | branch queue/decisions-log; approved by the owner on 2026-12-23 |
| Release 0.2.0 | merged | #132 | branch queue/release-0.2.0; notes, screenshots and code check; the live check, tag, draft and publishing are the owner's |
| AO15 Program lead: switch and preview | merged | #133 | branch queue/program-lead-preview; approved by the owner on 2026-12-24 and confirmed the same day; sends nothing; the approved rule wording goes in with AO16 |
| AO16 Program lead: the note | merged | #138 | branch queue/program-lead-note; approved by the owner on 2026-12-24 with the wording for AGENTS.md and SECURITY.md; runs only on a click |
| One line per agent turn | merged | #134 | branch queue/turn-records; approved by the owner on 2026-12-24, before AR2; no rule change |
| AR1 Agent roles spec and roadmap rows | merged | #135 | branch queue/agent-roles-spec; documents only; AR1 to AR4 approved by the owner on 2026-12-24, AR5 to AR13 not |
| 2D and 3D asset workflow in the agent roles spec | merged | #140 | branch queue/asset-workflow-spec; documents only; asked for by the owner on 2026-12-24, not approved to build |
| AR2 Start command | merged | #136 | branch queue/runner-run; approved by the owner on 2026-12-24; no rule change |
| AR3 Error text of a failed check | merged | #137 | branch queue/failed-check-log; approved by the owner on 2026-12-24; no rule change |
| Program lead panel at the top of Home | merged | #139 | branch queue/lead-panel-top; asked for by the owner on 2026-12-24 |
| Home as a dashboard: charts with their lists on a click, a fuller program lead panel | merged | #141 | branch queue/home-dashboard; asked for by the owner on 2026-12-24 |
| GS1 Is this project ready? | merged | #142 | branch queue/project-ready; approved by the owner on 2026-12-24 |
| GS2 Survey with recorded answers | merged | #143 | branch queue/survey; approved by the owner on 2026-12-24; no rule change |
| GS3 The list of needs over MCP | merged | #144 | branch queue/needs-mcp; approved by the owner on 2026-12-24; read-only; no rule change |
| Survey asks which programs a project needs | merged | #145 | branch queue/survey-programs; from the owner's first try of the survey; no rule change |
| Agent roles spec: a later section taken out | merged | #146 | branch queue/agent-roles-trim; documents only; asked for by the owner on 2026-12-24 |
| Survey: documents as a kind, optional programs | merged | #147 | branch queue/survey-kinds; approved by the owner on 2026-12-24; tests are not required of documents; no rule change |
| Survey: a changed answer is not lost | merged | #148 | branch queue/survey-keep; from the owner's use of the survey on 2026-12-24; no rule change |
| GS4 New project | merged | #149 | branch queue/new-project; approved by the owner on 2026-12-24 with the write rule in AGENTS.md, which is added here as approved |
| GS5 Fill the gaps | merged | #150 | branch queue/onboarding; covered by the owner's approval of 2026-12-24 |
| GS6 AI drafts over MCP | merged | #152 | branch queue/ai-drafts; covered by the owner's approval of 2026-12-24 |
| MP11 Add and edit items | merged | #153 | branch queue/edit-items; covered by the owner's approval of 2026-12-24 |
| Release notes 0.2.0, second pass | merged | #154 | branch queue/release-notes; asked for by the owner on 2026-12-25 |
| Design critique of every page | merged | #155 | branch queue/design-critique-all-pages; asked for by the owner on 2026-12-25 |
| Retire the Flow view | merged | #156 | branch queue/retire-flow; approved by the owner on 2026-12-25 |
| Item dependencies: read all, show, pick | merged | #157 | branch queue/item-dependencies, on top of #156; approved by the owner on 2026-12-25 |
| Screenshots, roadmap and to-do check | merged | #158 | branch queue/screens-and-roadmap; asked for by the owner on 2026-12-25 |
| Spec tables wrongly counted as items | merged | #159 | branch queue/spec-rows; approved by the owner on 2026-12-25 |
| Warn when a folder is behind main | merged | #160 | branch queue/folder-behind; approved by the owner on 2026-12-25 |
| Finished rows counted as to do, finished sessions missing from Home | merged | #161 | branch queue/finished-work; approved by the owner on 2026-12-25 |
| Run log taken for the lead prompt in hand-offs | merged | #162 | branch queue/lead-prompt; found in the release check of 0.2.0 on 2026-12-26 |
| Release 0.2.0 marked as published | merged | #164 | branch queue/release-done; the release was asked for by the owner on 2026-12-26 |
| CP2 Share agents and skills folders | merged | #165 | branch queue/shared-agents; CP1 to CP6 approved by the owner on 2026-12-26 |
| CP3 Rust reviewer and test runner agents | merged | #166 | branch queue/two-agents, on top of CP2; CP1 to CP6 approved by the owner on 2026-12-26 |
| CP5 /vibe-next skill | merged | #167 | branch queue/vibe-next, on top of CP3; CP1 to CP6 approved by the owner on 2026-12-26 |
| CP4 Claude project setup guide | merged | #168 | branch queue/claude-guide; the owner tries the guide after the merge; CP1 to CP6 approved by the owner on 2026-12-26 |
| CP6 Hosted MCP server spec | in review | #169 | branch queue/hosted-spec, on top of CP4; design only; CP1 to CP6 approved by the owner on 2026-12-26 |
| [i64] Run oratio-vibe-1798354706, item 1: shared discovery code | blocked | | needs a worktree-explorer change first: v0.4.0 exports no shared folder walk (its `walk` is private and skips `.github`-only folders) |
| [i78] C5 follow-up: job limits settings screen | in review | #172 | branch queue/job-limits-settings |
| [i84] C8 follow-up: confirm the Codex adapter | blocked | | Codex is not installed |
| [i86] C9 follow-up: confirm the ACP adapter | blocked | | no ACP agent is installed |
| [i93] MP1 follow-up: approval of an earlier commit | in review | #173 | branch queue/earlier-commit-approval, on top of #172 |
| [i99] MP6 session guard settings | in review | #174 | branch queue/session-guard, on top of #173 |
| [i103] MP10 owners, dates and milestones | in review | #175 | branch queue/owners-dates, on top of #174 |
| [i105] MP12 simpler navigation, the rest | in review | #176 | branch queue/simpler-nav, on top of #175 |
| [i145] CP4 setup guide check | needs decision | | the guide is written (#168); only the owner knows whether a project was set up from it |
| [i174] Age of Needs you rows | in review | #177 | branch queue/row-age, on top of #176; age is since the row's line was last committed |
| [i175] Sessions follow-ups | in review | #178 | branch queue/sessions-followups; process-alive part in #180 |
| [i176] MP1 check: Landed against a real repository | in review | #179 | branch queue/landed-check; merge and squash checked, no rebase merge of several commits found |

## Decisions asked

Run oratio-vibe-1798354706 (2026-12-27), asked at the end, not answered yet:

- [i145]: was a Claude project set up from docs/claude-project-guide.md, and did one item reach a pull request?
- [i175]: may the app read the computer's process list to tell whether another tool's session is alive? Yes (2026-12-27), built in #180.

## Operational checklist

- [ ] Run `claude auth login` again, or `claude setup-token` for unattended jobs: the CLI warned on 2026-12-26 that the sign-in can end at any time until 2026-12-28.
- [ ] Merge #172 to #179 in that order; each is on top of the one before. #179 also holds this ledger's last rows.
- [ ] Install Codex and an ACP agent if [i84] and [i86] are to be confirmed.

- [ ] E1, only if the Actions mode is wanted: the owner's setup steps in docs/github-actions-mode.md (private repository, protected environment with the API key, branch protection, pinned action commits) and a first trial run.
- [ ] AR4, in January 2027: the owner sets up the test repository, the rule on its main branch and the token.
- [x] Release 0.2.0: published on 2026-12-26.

C7 auto-merge (owner):
- Set up an independent code and security review check with its own app; make it required; it must report failure, never neutral or skipped, when it does not approve.
- In the ruleset: require code-owner review, dismiss stale approvals on push, bind every required check to its app, no bypass for the runner's identity.
- CODEOWNERS already covers the review paths of spec section 7.1: it names the owner for every path.

## Ready for the next queue

C5 follow-up, MP1 follow-up, MP6, MP10 and the rest of MP12. Being listed here is not approval.
