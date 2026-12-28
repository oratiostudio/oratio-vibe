# Agent fingerprint fixtures

Signals that coding agents leave in pull request, commit and branch metadata, collected with read-only `gh` queries from
the maintainers' repositories in December 2026. These are the test data for the agent classifier (which is separate work).

## What is in a fixture

One JSON file per label. Each case is one combination of signals with a `kind`, a `role` and a `synthetic` flag:

- `role` is `authored` (the agent made it), `involved` (it reviewed, commented, was asked to work or added a trailer) or
  `none` (no coding agent: the negatives).
- `synthetic: false` means at least one real record carried exactly these signals together (it may have carried others).
- `synthetic: true` means the case is hand-written and was **not observed**. Do not treat it as evidence of how a vendor
  signs its work.

The files are built from a fixed set of fields, never by redacting raw responses: account type and well-known public bot
logins, app slugs, event names, agent trailer names with the vendor's public noreply address, the branch prefix with a
`placeholder` suffix, and booleans. There are no repository names, people, titles, messages, identifiers, links or dates.
`tests/agent_fixtures.rs` rejects any other field or value.

## Signal table

Confidence says how much one signal alone tells about the role given. Counts are real records matching the case, shown
exactly below 10 and as a band above. They count records, not distinct pull requests.

| Signal | Cases | Confidence | Real examples |
| --- | --- | --- | --- |
| Claude co-author trailer on a commit (both key spellings; the model name varies) | `claude-commit-coauthor-trailer`, `claude-commit-coauthor-lowercase-key` | High | 100+ each |
| Same, another model name | `claude-commit-coauthor-other-model` | High | 100+ |
| Same, name without a model | `claude-commit-coauthor-no-model` | High | 6 |
| Commit author and committer are the `claude` account | `claude-commit-vendor-account` | High | 10-99 |
| `Claude-Session` trailer with a session link | `claude-commit-session-trailer` | High | 10-99 |
| "Generated with Claude Code" footer on a pull request from a `claude/` branch | `claude-pr-footer-and-branch` | High | 100+ |
| Session link in a pull request body | `claude-pr-session-link` | Medium: links can be pasted | 10-99 |
| Pull request created through the `claude` app | `claude-pr-via-app` | High | 7 |
| `claude/` head branch | `claude-pr-branch-prefix`, `claude-branch-prefix` | Medium: anyone can use the name | 100+ pull requests, 2 branches |
| Review by `copilot-pull-request-reviewer[bot]` | `copilot-review` | High, involvement only | 100+ |
| Review comment by `Copilot` | `copilot-review-comment` | High, involvement only | 100+ |
| Review by `copilot-swe-agent[bot]` | `copilot-swe-agent-review` | High, involvement only | 4 |
| `copilot_work_started` event from the reviewer app | `copilot-review-event` | High, involvement only | 100+ |
| `copilot_work_started` event from the agent app | `copilot-agent-event` | High, involvement only | 3 |
| Copilot co-author trailers (agent, app, Autofix) | `copilot-commit-swe-agent-trailer`, `copilot-commit-app-trailer`, `copilot-commit-autofix-trailer` | High, involvement only | 8, 9, 4 |
| Copilot co-author trailer under the plain name | `copilot-commit-short-name-trailer` | High, involvement only | 3 |
| Pull request marked as performed through the `copilot-swe-agent` app | `copilot-pr-via-app` | Low: a single example | 1 |
| Pull request opened by the `Copilot` bot from a `copilot/` branch | `copilot-synthetic-pr-bot-author` | Unverified | 0 (synthetic) |
| `copilot/` branch | `copilot-synthetic-branch-prefix` | Unverified | 0 (synthetic) |
| Commit author and committer are the `cursoragent` account | `cursor-commit-agent-account` | High | 5 |
| Commit authored by `cursor[bot]` | `cursor-commit-bot-author` | High: a single example | 1 |
| Cursor Agent co-author trailer | `cursor-commit-trailer` | High | 4 |
| Pull request created through the `cursor` app from a `cursor/` branch | `cursor-pr-via-app-and-branch` | High | 5 |
| Cursor link in a pull request body | `cursor-pr-link` | Medium: links can be pasted | 5 |
| Issue created through the `cursor` app | `cursor-issue-via-app` | High, involvement only | 10-99 |
| `codex/` branch | `codex-synthetic-branch-prefix` | Unverified | 0 (synthetic) |
| Review by `chatgpt-codex-connector[bot]` | `codex-synthetic-review` | Unverified | 0 (synthetic) |
| `devin/` branch, `devin-ai-integration[bot]` | `devin-synthetic-branch-prefix`, `devin-synthetic-pr-bot-author` | Unverified | 0 (synthetic) |
| No agent signal: human pull request, commit, web merge, branch | `human-pr-feature-branch`, `human-commit-plain`, `human-commit-web-merge`, `human-branch` | Negative | 2, 100+, 100+, 2 |
| Dependabot pull request, commit and check run | `bot-dependabot-pr`, `bot-dependabot-commit`, `bot-dependabot-check` | Negative | 10-99, 10-99, 3 |
| Other ordinary automation: Actions check run, code scanning review | `bot-actions-check`, `bot-code-scanning-review` | Negative | 100+, 1 |

## Agents with no real example

**Codex** and **Devin** left no signal in the surveyed metadata. Their cases are synthetic, and the bot logins in them are
unverified recollections of the vendors' public names. Copilot was observed reviewing and co-authoring, but no pull
request **authored** by the Copilot coding agent and no `copilot/` branch was observed.

**Grok Build** and **Antigravity** have no fixture. A user on the Cursor forum reported that Grok Build adds a co-author trailer with its own
name and Cursor's address; the survey did not observe it and the vendor does not document it. The classifier reads that name as Grok
Build with low confidence, and not as Cursor. For Antigravity no trailer, bot login, address or branch prefix is documented; only
its whole name in a co-author trailer counts, with low confidence.

## Things the classifier should know

- The name in a Claude trailer is not fixed. `Claude` alone, `Claude Sonnet`, `Claude Haiku`, `Claude Sonnet 5.5`,
  `Claude Sonnet 5.6`, `Claude Opus 5.5`, `Claude Haiku 5.5` and `Claude Fable 5.2` were all observed, and new models
  will add more. Match on the vendor address or the `Claude` prefix, never on the full name.
- A few Claude trailers had a full-width at sign in the address, so an exact address match misses them.
- Copilot trailers also vary in name; match on the vendor address or the bot login.
- The `claude` and `cursoragent` accounts have account type `User`, not `Bot`. Account type alone misses them.
- A pull request created through an agent app still shows a person as its author (`app_slug` carries the signal).
- No coding agent appeared as a check run app in the surveyed pull request heads.
- "No agent signal" does not prove a person did the work; the human cases only mean nothing identified an agent.
- A human-typed branch prefix or trailer can imitate any of these.
- The survey did not cover workflow runs, commits reachable only from unmerged branches without a pull request, or
  agents' local session files.
