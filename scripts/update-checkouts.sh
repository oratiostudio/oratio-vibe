#!/bin/bash
# Keeps the checkouts Oratio Vibe reads up to date, so that its views are not stale.
#
#   scripts/update-checkouts.sh <folder>
#
# For each git repository directly under <folder>, fetches and fast-forwards it only when the default
# branch is checked out and no tracked file has a change. It never merges, rebases, stashes, resets,
# switches branch or pushes. Git itself refuses a fast-forward that would overwrite an untracked file.
# Worktrees are left alone. One line is printed for each repository that was updated or could not be.
set -u

if [ $# -ne 1 ] || [ ! -d "$1" ]; then
  echo "usage: $0 <folder that holds your repositories>" >&2
  exit 2
fi
root=$(cd -- "$1" && pwd -P) || exit 2

# Run unattended: fail instead of asking for a password or passphrase.
export GIT_TERMINAL_PROMPT=0
export GIT_SSH_COMMAND="${GIT_SSH_COMMAND:-ssh -o BatchMode=yes -o ConnectTimeout=15}"

say() { printf '%s %s: %s\n' "$(date '+%Y-%m-%d %H:%M')" "$1" "$2"; }

for dir in "$root"/*/; do
  dir=${dir%/}
  # A linked worktree has a .git file, not a folder.
  [ -d "$dir/.git" ] || continue
  name=${dir##*/}

  head=$(git -C "$dir" symbolic-ref --quiet --short HEAD) || continue
  default=$(git -C "$dir" symbolic-ref --quiet --short refs/remotes/origin/HEAD) || continue
  [ "$head" = "${default#origin/}" ] || continue

  if ! git -C "$dir" fetch --quiet --no-tags origin "$head" 2>/dev/null; then
    say "$name" "fetch failed"
    continue
  fi
  behind=$(git -C "$dir" rev-list --count "HEAD..refs/remotes/origin/$head" 2>/dev/null) || continue
  [ "$behind" -gt 0 ] || continue

  if [ -n "$(git -C "$dir" status --porcelain --untracked-files=no)" ]; then
    say "$name" "$behind behind, not updated: uncommitted changes"
  elif git -C "$dir" merge --ff-only --quiet "refs/remotes/origin/$head" >/dev/null 2>&1; then
    say "$name" "updated by $behind commits"
  else
    say "$name" "$behind behind, not updated: git refused the fast-forward"
  fi
done
