//! When each "Needs you" row's line was last changed, from `git blame`: the source of its age (org view spec 5).
//! A row edited or moved since it was written counts from then, so the app says "last changed", not "open since".

use crate::manifest::TrackerKind;
use crate::model::{Project, State};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const SECS: u64 = 10;
const MAX_BYTES: u64 = 2 * 1024 * 1024;
/// Past this many rows in one file the rest get no age, which also keeps the command line short.
const MAX_LINES: usize = 200;

/// The key of a row in [`Project::changed`].
pub fn key(file: &str, line: u32) -> String {
    format!("{file}:{line}")
}

/// Commit time, in seconds since 1970, of the line of every row that can wait for the owner. A row without one was not
/// committed yet, or its history could not be read.
pub fn read(root: &Path, p: &Project) -> BTreeMap<String, i64> {
    let mut wanted: BTreeMap<&str, BTreeSet<u32>> = BTreeMap::new();
    let tracked = p.tracked.iter().filter(|t| {
        matches!(t.kind, TrackerKind::Owner | TrackerKind::Decisions) && t.item.state != State::Done
    });
    let held = p
        .queue
        .on_hold
        .iter()
        // the holds `needs_you` leaves out would use up the file's lines
        .filter(|h| !crate::org::waits_for_others(&h.reason))
        .filter_map(|h| p.items.iter().find(|i| i.id == h.id));
    for it in tracked.map(|t| &t.item).chain(held) {
        if it.line > 0 {
            wanted.entry(&it.file).or_default().insert(it.line);
        }
    }
    let mut out = BTreeMap::new();
    // a shallow clone dates every older line to the commit it was cut at, and an old git would fetch into a partial one
    if wanted.is_empty()
        || crate::timeline::would_fetch(
            root,
            &crate::git::run(root, &["--version"]).unwrap_or_default(),
        )
        || crate::git::run(root, &["rev-parse", "--is-shallow-repository"])
            .map_or(true, |s| s.trim() != "false")
    {
        return out;
    }
    for (file, lines) in wanted {
        let ranges: Vec<String> = lines
            .iter()
            .take(MAX_LINES)
            .map(|n| format!("-L{n},{n}"))
            .collect();
        let mut args = vec![
            "blame",
            "--line-porcelain",
            "--no-textconv",
            // a list of commits to skip that this repository does not have would fail the whole blame
            "--ignore-revs-file=",
        ];
        args.extend(ranges.iter().map(String::as_str));
        args.extend(["--", file]);
        let Ok(got) = crate::git::run_limited(root, &args, SECS, MAX_BYTES) else {
            continue;
        };
        if got.success && !got.truncated {
            for (line, time) in parse(&got.stdout) {
                out.insert(key(file, line), time);
            }
        }
    }
    out
}

/// `(line, commit time)` of each committed line in `git blame --line-porcelain`.
fn parse(text: &str) -> Vec<(u32, i64)> {
    let mut out = vec![];
    let mut line = None;
    for l in text.lines() {
        // the line itself starts with a tab, so it can never be taken for a header
        if let Some(t) = l.strip_prefix("committer-time ") {
            if let (Some(n), Ok(t)) = (line, t.parse()) {
                out.push((n, t));
            }
        } else if !l.starts_with('\t') {
            let mut words = l.split(' ');
            let sha = words.next().unwrap_or("");
            if sha.len() >= 40 && sha.bytes().all(|b| b.is_ascii_hexdigit()) {
                // all zeros: the line is not committed
                line = sha
                    .bytes()
                    .any(|b| b != b'0')
                    .then(|| words.nth(1).and_then(|n| n.parse().ok()))
                    .flatten();
            }
        }
    }
    out
}

/// Whole days from `then` to `now`, never negative.
pub fn days(then: i64, now: i64) -> u64 {
    (now - then).max(0) as u64 / 86_400
}

#[cfg(test)]
mod tests {
    use super::*;

    fn git(dir: &Path, date: &str, args: &[&str]) {
        let ok = std::process::Command::new("git")
            .arg("-C")
            .arg(dir)
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@example.invalid",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .env("GIT_COMMITTER_DATE", date)
            .status()
            .unwrap();
        assert!(ok.success(), "{args:?}");
    }

    #[test]
    fn a_row_is_as_old_as_the_commit_that_last_changed_its_line() {
        let d = tempfile::tempdir().unwrap();
        let at = d.path();
        let owner = at.join("OWNER_TODOS.md");
        git(at, "", &["init", "-q"]);
        std::fs::write(&owner, "# Owner\n\n- [ ] Get a key\n- [ ] Sign\n").unwrap();
        std::fs::create_dir(at.join(".agentic")).unwrap();
        std::fs::write(
            at.join(crate::manifest::MANIFEST_PATH),
            "schema = 1\norg = \"acme\"\n[[trackers]]\npath = \"OWNER_TODOS.md\"\nkind = \"owner\"\n",
        )
        .unwrap();
        git(at, "", &["add", "."]);
        git(at, "@1000000 +0000", &["commit", "-qm", "a"]);
        std::fs::write(&owner, "# Owner\n\n- [ ] Get a key\n- [ ] Sign it\n").unwrap();
        git(at, "@2000000 +0000", &["commit", "-qam", "b"]);
        std::fs::write(
            &owner,
            "# Owner\n\n- [ ] Get a key\n- [ ] Sign it\n- [ ] New\n",
        )
        .unwrap();

        let p = crate::scan::scan_project(at.to_str().unwrap(), &Default::default()).unwrap();
        assert_eq!(p.changed.get("OWNER_TODOS.md:3"), Some(&1_000_000), "{p:?}");
        assert_eq!(p.changed.get("OWNER_TODOS.md:4"), Some(&2_000_000));
        // not committed yet, so no age
        assert_eq!(p.changed.get("OWNER_TODOS.md:5"), None);
        let rows = crate::org::needs_you(&[&p]);
        assert_eq!(rows.iter().filter(|r| r.age_days.is_some()).count(), 2);
    }

    #[test]
    fn held_rows_have_an_age_and_a_shallow_clone_has_none() {
        let d = tempfile::tempdir().unwrap();
        let at = d.path().join("full");
        std::fs::create_dir(&at).unwrap();
        git(&at, "", &["init", "-q"]);
        std::fs::write(
            at.join("ROADMAP.md"),
            "# Plan\n\n- [ ] Obtain the signing certificate (needs owner)\n",
        )
        .unwrap();
        git(&at, "", &["add", "."]);
        git(&at, "@1000000 +0000", &["commit", "-qm", "a"]);
        git(
            &at,
            "@2000000 +0000",
            &["commit", "-qm", "b", "--allow-empty"],
        );
        let scan =
            |p: &Path| crate::scan::scan_project(p.to_str().unwrap(), &Default::default()).unwrap();
        let p = scan(&at);
        assert!(!p.queue.on_hold.is_empty(), "{:?}", p.queue);
        assert_eq!(p.changed.get("ROADMAP.md:3"), Some(&1_000_000));

        let from = format!("file://{}", at.display());
        git(d.path(), "", &["clone", "-q", "--depth=1", &from, "cut"]);
        assert!(scan(&d.path().join("cut")).changed.is_empty());
    }

    #[test]
    fn days_are_whole_and_never_negative() {
        assert_eq!(days(0, 86_399), 0);
        assert_eq!(days(0, 172_800), 2);
        assert_eq!(days(100, 0), 0);
    }
}
