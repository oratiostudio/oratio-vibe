#!/bin/bash
# Tests update-checkouts.sh against throwaway repositories. Run: scripts/update-checkouts.test.sh
set -eu

script="$(cd -- "$(dirname -- "$0")" && pwd -P)/update-checkouts.sh"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
export GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@example.invalid GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@example.invalid

git init -q --bare -b main "$tmp/origin.git"
git clone -q "$tmp/origin.git" "$tmp/seed" 2>/dev/null
echo one > "$tmp/seed/a.txt"
git -C "$tmp/seed" add a.txt
git -C "$tmp/seed" commit -qm one
git -C "$tmp/seed" push -q origin main

mkdir "$tmp/root"
for n in "clean one" dirty branch untracked clash diverged; do
  git clone -q "$tmp/origin.git" "$tmp/root/$n"
done
echo local > "$tmp/root/dirty/a.txt"
git -C "$tmp/root/branch" switch -qc work
echo note > "$tmp/root/untracked/note.txt"
echo mine > "$tmp/root/clash/b.txt"
git -C "$tmp/root/diverged" commit -q --allow-empty -m mine

echo two > "$tmp/seed/b.txt"
git -C "$tmp/seed" add b.txt
git -C "$tmp/seed" commit -qm two
git -C "$tmp/seed" push -q origin main
new=$(git -C "$tmp/seed" rev-parse HEAD)

out=$("$script" "$tmp/root")

fail() { echo "FAIL: $1"; echo "$out"; exit 1; }
at_new() { [ "$(git -C "$tmp/root/$1" rev-parse HEAD)" = "$new" ]; }

at_new "clean one" || fail "a clean checkout is updated"
at_new untracked || fail "an unrelated untracked file does not stop the update"
[ -f "$tmp/root/untracked/note.txt" ] || fail "the untracked file stays"
! at_new dirty || fail "a changed tracked file stops the update"
[ "$(cat "$tmp/root/dirty/a.txt")" = local ] || fail "the change stays"
! at_new branch || fail "another branch is left alone"
! at_new clash || fail "an untracked file in the way stops the update"
[ "$(cat "$tmp/root/clash/b.txt")" = mine ] || fail "the untracked file is not overwritten"
! at_new diverged || fail "a diverged branch is not merged"
case "$out" in *"dirty: 1 behind, not updated: uncommitted changes"*) ;; *) fail "the dirty one is reported" ;; esac
if "$script" 2>/dev/null; then fail "no folder is refused"; fi
if "$script" "$tmp/nope" 2>/dev/null; then fail "a missing folder is refused"; fi
echo "ok"
