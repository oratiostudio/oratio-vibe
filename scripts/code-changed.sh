#!/usr/bin/env bash
# Reads changed paths on standard input, one per line, and prints "false" when all of them are
# documents that no build or test reads, else "true". No paths at all counts as "true".
set -euo pipefail

code=false
seen=false
while IFS= read -r f; do
  seen=true
  case "$f" in
    # read by tests in crates/project-runner/tests
    docs/claude-project-guide.md | docs/examples/*) code=true ;;
    docs/* | build-log/* | LICENSE) ;;
    # other Markdown in a folder can be built into the app, such as crates/project-core/src/*.md
    */*) code=true ;;
    *.md) ;;
    *) code=true ;;
  esac
done
[ "$seen" = true ] || code=true
echo "$code"
