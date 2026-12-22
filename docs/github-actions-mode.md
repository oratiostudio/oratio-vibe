# GitHub Actions mode (private repositories only)

An alternative to the local `project-runner` for running an approved queue: a workflow in your own repository starts the
next item when the previous one's pull request is merged. It is described in the
[lead runner spec](specs/lead-runner.md) (sections 4.1 and 7.2). The example is
[examples/agent-queue.yml](examples/agent-queue.yml).

**Status.** The example is documentation. It is not installed in this repository and has not been run on GitHub. No agent
session was run with it. The inputs of the Claude Code GitHub Action (`anthropic_api_key`, `github_token`, `prompt`,
`claude_args`, `allowed_bots`) and the command line flags passed through it are written from knowledge of the action's
version 1 and the runner's Claude Code adapter. Check them against the `action.yml` of the commit you pin, and try it on
a repository you can afford to break. Some of the example's shell steps (the green check, item picking and publishing)
are tested with a fake `gh` in `crates/project-runner/tests/actions_example.rs`; that says nothing about how GitHub or the
action behave.

## Do not use it on a public repository

The workflow puts an API key in a job that works on repository content. Each job that could start the queue is skipped
unless GitHub says the repository is private. Keep that condition. Anyone who can push a branch to a private repository
can write a workflow, so the environment rule below matters there too.

## How it works

| Job | Token permissions | Has the API key | What it does |
|---|---|---|---|
| `chain` | `actions: write` | no | On a merged `queue/` pull request, starts the workflow on the default branch |
| `next` | read contents, checks, pull requests | no | Waits for the required checks on the default branch, then picks the next approved item |
| `agent` | read contents | yes | Runs the action with file tools only, and saves the change as a patch |
| `publish` | write contents, pull requests | no | Checks the patch, ticks the tracker row, pushes `queue/<id>` and opens the pull request |

Nothing merges. A person reviews and merges each pull request, and that merge starts the next item. You start the first
one by hand (**Actions**, **Agent queue**, **Run workflow**, on the default branch), and do the same after fixing
whatever stopped the queue.

A run for a merged pull request hands over with `workflow_dispatch` rather than running the agent itself, so the
workflow file and the branch the key is released to are always the default branch. That run is started by the Actions
bot, which the action is expected to refuse unless `allowed_bots` names it.

## The queue lives in the repository

- `.github/agent-queue.txt` is the approval: one item per line, in order, as `<id> <sha256 of the tracker row>`. Lines
  starting with `#` are ignored. Ids are letters, digits and hyphens, up to 40 characters.
- `ROADMAP.md` is the state. A row is `- [ ] <id> <text>`, and `publish` changes it to `- [x]` in the item's pull request,
  so merging the pull request is what marks it done. This row format is what the example expects; the app's own tracker
  reading is not limited to it.
- A branch `queue/<id>` or an open `queue/` pull request means the item is in flight.

To approve an item, take the hash of its row exactly as it is in the file, without the line ending:

```sh
grep -E '^- \[ \] X1 ' ROADMAP.md | tr -d '\r\n' | shasum -a 256
```

Add `X1 <hash>` to the queue file through a reviewed pull request. Editing the row afterwards stops the queue until the
hash is updated.

Items run strictly in file order, so list an item after the ones it depends on. The queue stops, and starts nothing
further, when the default branch is not green, a row changed or is missing, a row is marked `- [~]`, a queue pull request
is open, or `queue/<id>` already exists for an unfinished item (for example after you closed its pull request without
merging: delete the branch to try again, or remove the line).

## Setting it up

These steps need the repository owner. Nothing here does them for you.

- [ ] Confirm the repository is private.
- [ ] Create an environment named `agent-queue`. Limit its deployment branches to the default branch, and add required
  reviewers if you want to approve each agent run. Which protection rules a private repository can use depends on your
  GitHub plan: check yours. Without the branch limit, do not add the key.
- [ ] Add the API key as the secret `ANTHROPIC_API_KEY` **of that environment**, not as a repository secret, which any
  workflow on any branch could read. Use a key with a spending limit of its own.
- [ ] Allow GitHub Actions to create pull requests (repository **Settings**, **Actions**, **General**).
- [ ] Protect the default branch: require a pull request with a review, require your checks, and require code-owner review
  for `.github/`, `AGENTS.md`, `CLAUDE.md`, `prompts/` and any `CODEOWNERS` file.
- [ ] Copy the example to `.github/workflows/agent-queue.yml`, keep that file name (`chain` starts it by name), list your
  required check names in `REQUIRED_CHECKS`, and replace each `FULL_COMMIT_SHA` with a commit you have checked. The
  `actions/checkout` pin is the one this repository uses. Never pin a tag or a branch.

## Limits and risks

- **Checks on the queue's pull requests do not start by themselves.** GitHub does not start workflows for events made with
  the workflow's own token, so a pull request opened by `publish` gets no CI run. Close and reopen it to run the checks,
  or have `publish` use a GitHub App installation token (another secret to create and guard; give it no workflow
  permission).
- **Your CI then runs the agent's code** before you have reviewed it, with whatever secrets and permissions your pull
  request jobs have. Remove them, or put them behind a protected environment, first.
- **Allowing Actions to create pull requests also lets them approve.** GitHub has one setting for both, so any workflow
  with `pull-requests: write` can then add an approval. Check that such an approval cannot satisfy your review rule
  (requiring code-owner review is one way).
- **The agent has no shell**, so it cannot build or test. Your checks do that. There is no automatic further turn when a
  check fails: push a fix yourself, or close the pull request, delete the branch and run the workflow again.
- **It is weaker than the local runner.** The only limits are the job's `timeout-minutes` and `--max-budget-usd`, per
  attempt. There is no token limit, global stop, audit log or app view of the job. To stop the queue, disable the
  workflow and cancel the run.
- **The agent is not fully contained.** Its job holds the API key, and the action is third-party code. The file tools and
  `--restricted` reduce what the agent can reach; they are not a sandbox. The write token is in a different job, which
  runs nothing from the repository.
- **Item text reaches the model.** It is marked as data, which does not prevent prompt injection. Approve only rows you
  have read.
- **Use one of the two modes on a repository, not both.** Both use `queue/` branches, and the local runner's CI exposure
  check is expected to flag a workflow like this one.
