# The first real run of the lead runner

Step AR4 of [the agent roles spec](specs/agent-roles.md). Until this run, `project-runner` has only met a fake agent and a fake GitHub. It is done
on a public repository made for it, with made-up code. In the commands below, replace `OWNER` with your GitHub account name.

You need `gh` (signed in), git 2.41 or newer, Claude Code 2.1.257 or newer (signed in), Rust, and a computer that stays awake. The agent's work counts toward your Claude usage.

## 1. The test repository

From the folder of this repository, on the branch or version that has this file:

```bash
cp -R docs/examples/runner-test-repo ~/runner-test && cd ~/runner-test && git init -q -b main && git add -A && git commit -q -m "Start" && gh repo create OWNER/runner-test --public --source . --push
```

Wait until the check `test` is green on GitHub under **Actions**. It has to have run on `main` before the runner starts anything.

## 2. The rule on main

This asks for a pull request, with no approval needed, and for the check `test` of GitHub Actions:

```bash
gh api --method POST repos/OWNER/runner-test/rulesets --input - <<'JSON'
{
  "name": "protect main",
  "target": "branch",
  "enforcement": "active",
  "conditions": { "ref_name": { "include": ["~DEFAULT_BRANCH"], "exclude": [] } },
  "rules": [
    { "type": "deletion" },
    { "type": "non_fast_forward" },
    { "type": "pull_request", "parameters": { "required_approving_review_count": 0, "dismiss_stale_reviews_on_push": false, "require_code_owner_review": false, "require_last_push_approval": false, "required_review_thread_resolution": false } },
    { "type": "required_status_checks", "parameters": { "strict_required_status_checks_policy": false, "required_status_checks": [ { "context": "test", "integration_id": 15368 } ] } }
  ]
}
JSON
```

## 3. The token

On GitHub: your picture > **Settings** > **Developer settings** > **Personal access tokens** > **Fine-grained tokens** > **Generate new token**.

- **Expiration:** 7 days.
- **Repository access:** **Only select repositories**, and only `runner-test`.
- **Repository permissions:** **Contents** read and write, **Pull requests** read and write, **Actions** read-only, **Commit statuses** read-only. **Metadata** read-only is added by itself.
- Nothing else: no **Administration**, no **Workflows**.

GitHub has no permission for reading checks on this kind of token. On a public repository they should be readable without one; the run shows whether that is so.

Choose **Generate token** and copy it. Do not paste it into a chat, a file or a command.

## 4. The runner

In the folder of this repository, build it:

```bash
cargo build --release --locked -p project-runner
```

Store the token from the clipboard, then empty the clipboard (macOS):

```bash
pbpaste | ./target/release/project-runner token set && pbcopy </dev/null
```

Write the settings, in the app's data folder. This turns the runner on for this one repository, with low limits. `not_contained` is your word that you accept what
[SECURITY.md](../SECURITY.md#the-lead-runner-project-runner) says: only Claude Code's own permissions hold the agent.

```bash
cat > "$HOME/Library/Application Support/dev.project-explorer.app/runner.json" <<'JSON'
{
  "enabled": true,
  "repositories": ["OWNER/runner-test"],
  "limits": { "tokens": 2000000, "usd": 3, "turns": 40, "minutes": 30 },
  "run": { "commit_name": "Runner", "commit_email": "runner@example.invalid", "not_contained": true, "model": "sonnet", "turn_minutes": 10 }
}
JSON
```

Ask whether a job could start:

```bash
./target/release/project-runner check OWNER/runner-test
```

It may name gaps that keep auto-merge off. Those do not matter here: auto-merge is not turned on.

## 5. The run

Keep this running in one terminal, and use another for the rest. The app's **Live** tab shows the same.

```bash
./target/release/project-runner run
```

1. **One item to a merge.** `./target/release/project-runner approve OWNER/runner-test` lists the items with their ids. Run it again with the id of the first item and confirm. When its
   pull request is green, read it and merge it yourself on GitHub.
2. **One failed check repaired.** Approve the second item once the first is done. The agent cannot run commands, so it cannot know the checksum: the first
   push should fail, and the log tells the next turn the right value. Merge it when it is green.
3. **One job stopped halfway.** Approve the third item. While `run` says that it is building, press Ctrl-C. `project-runner jobs` should say `parked`, and no `claude` process of the runner should be left.

Then note what each job used (`project-runner jobs` and the **Live** tab), and look at **History of changes** there.

## 6. Afterwards

Turn the runner off by deleting `runner.json`, delete the token with `./target/release/project-runner token delete` and on GitHub, and delete the test repository if you do not need it.

## What the run showed

Not run yet.
