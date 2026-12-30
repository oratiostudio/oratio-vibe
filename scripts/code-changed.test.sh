#!/usr/bin/env bash
# Tests for code-changed.sh.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
failed=0

check() { # expected, then the changed paths
  local want="$1" got
  shift
  got="$(printf '%s\n' "$@" | bash "$here/code-changed.sh")"
  if [ "$got" != "$want" ]; then
    echo "expected $want, got $got for: $*"
    failed=1
  fi
}

check false ROADMAP.md
check false README.md docs/specs/companion.md docs/screenshots/home.png build-log/DEVLEAD_RUN.md LICENSE
check true ROADMAP.md src/App.tsx
check true crates/project-core/src/starter_lead.md
check true prompts/dev-lead.md
check true .claude/skills/vibe-next/SKILL.md
check true docs/claude-project-guide.md
check true docs/examples/agent-queue.yml
check true .github/workflows/ci.yml
check true Cargo.lock

got="$(bash "$here/code-changed.sh" </dev/null)"
[ "$got" = true ] || { echo "no paths should count as code, got $got"; failed=1; }

[ "$failed" = 0 ] && echo "code-changed: ok"
exit "$failed"
