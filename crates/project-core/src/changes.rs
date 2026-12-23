//! Cheap looks at a project that say whether a scan would find something new. Reads only: file times, and `git` queries that
//! leave the repository's index as it is. Nothing here asks GitHub.

use crate::git;
use crate::scan;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const MAX_OUTPUT: u64 = 4_000_000;
/// Refs, worktrees and changed files that are looked at one by one.
const MAX_ENTRIES: usize = 2000;

/// Size and time of what is at `path`, without following a link; empty when there is nothing.
fn stat(path: &Path) -> String {
    let Ok(m) = fs::symlink_metadata(path) else {
        return String::new();
    };
    let time = m
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    // the size of a folder says nothing portable
    let size = if m.is_file() { m.len() } else { 0 };
    format!("{size}@{time}")
}

fn digest(parts: &[String]) -> String {
    let mut h = Sha256::new();
    for part in parts {
        h.update((part.len() as u64).to_le_bytes());
        h.update(part.as_bytes());
    }
    h.finalize()
        .iter()
        .take(16)
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Changes when one of these files, relative to `root`, does. Empty for no files.
pub fn files_stamp(root: &Path, files: &[String]) -> String {
    if files.is_empty() {
        return String::new();
    }
    let parts: Vec<String> = files
        .iter()
        .flat_map(|f| [f.clone(), stat(&root.join(f))])
        .collect();
    digest(&parts)
}

/// The repository's own folder and the one it shares with its worktrees, found without running git.
fn git_dirs(root: &Path) -> Option<(PathBuf, PathBuf)> {
    let dot = root.join(".git");
    let own = if dot.is_dir() {
        dot
    } else {
        let text = fs::read_to_string(&dot).ok()?;
        root.join(text.strip_prefix("gitdir:")?.trim())
    };
    let common = match fs::read_to_string(own.join("commondir")) {
        Ok(to) => own.join(to.trim()),
        Err(_) => own.clone(),
    };
    Some((own, common))
}

fn stat_tree(dir: &Path, depth: usize, out: &mut Vec<String>) {
    out.push(stat(dir));
    let mut entries: Vec<_> = fs::read_dir(dir).into_iter().flatten().flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        if out.len() >= MAX_ENTRIES {
            return;
        }
        let path = e.path();
        out.push(e.file_name().to_string_lossy().into_owned());
        if depth > 0 && e.file_type().is_ok_and(|t| t.is_dir()) {
            stat_tree(&path, depth - 1, out);
        } else {
            out.push(stat(&path));
        }
    }
}

/// The times of the files git writes on a commit, a checkout, or a new or removed branch or worktree. It starts no program, so
/// it can be asked every few seconds for every project; edits to files that are not committed do not show in it.
pub fn peek(root: &Path) -> String {
    let Some((own, common)) = git_dirs(root) else {
        return String::new();
    };
    let mut parts: Vec<String> = [
        own.join("HEAD"),
        own.join("logs/HEAD"),
        common.join("config"),
        common.join("packed-refs"),
        common.join("reftable/tables.list"),
    ]
    .iter()
    .map(|p| stat(p))
    .collect();
    // on their own budgets, so that many branches do not hide a new worktree
    for (dir, depth) in [("worktrees", 0), ("refs/heads", 6)] {
        let mut found = Vec::new();
        stat_tree(&common.join(dir), depth, &mut found);
        parts.push(digest(&found));
    }
    let trees = fs::read_dir(common.join("worktrees"));
    for tree in trees.into_iter().flatten().flatten().take(MAX_ENTRIES) {
        // in the order the folder gives: the set above already says when it changed
        parts.push(tree.file_name().to_string_lossy().into_owned());
        parts.push(stat(&tree.path().join("HEAD")));
    }
    digest(&parts)
}

/// The folders of a repository's worktrees, the main one first, each with the branch checked out in it. Read from git's own
/// files, so it starts no program. A folder without git has one entry, itself. A worktree whose folder is gone, or holds
/// something else by now, is left out.
pub(crate) fn checkouts(root: &Path) -> Vec<(PathBuf, Option<String>)> {
    let branch = |dir: &Path| {
        let head = fs::read_to_string(dir.join("HEAD")).ok()?;
        let name = head.trim().strip_prefix("ref: refs/heads/")?;
        // with reftable the file is a stand-in
        (name != ".invalid").then(|| name.to_string())
    };
    let Some((own, common)) = git_dirs(root) else {
        return vec![(root.to_path_buf(), None)];
    };
    // seen from a worktree it is `…/.git/worktrees/x/../..`, which has no name
    let common = fs::canonicalize(&common).unwrap_or(common);
    let mut out = Vec::new();
    if common.file_name().is_some_and(|n| n == ".git") {
        if let Some(main) = common.parent() {
            out.push((main.to_path_buf(), branch(&common)));
        }
    }
    let trees = fs::read_dir(common.join("worktrees"));
    for tree in trees.into_iter().flatten().flatten().take(MAX_ENTRIES) {
        let own = tree.path();
        let Ok(to) = fs::read_to_string(own.join("gitdir")) else {
            continue;
        };
        // the path of the worktree's `.git` file, which can be relative to this folder
        let dot = own.join(to.trim());
        let Some(folder) = dot.parent() else {
            continue;
        };
        let back = git_dirs(folder).and_then(|(back, _)| fs::canonicalize(back).ok());
        if back.is_some() && back == fs::canonicalize(&own).ok() {
            out.push((folder.to_path_buf(), branch(&own)));
        }
    }
    if out.iter().all(|(p, _)| p != root) {
        out.push((root.to_path_buf(), branch(&own)));
    }
    out
}

/// Paths of the changed tracked files in `git status --porcelain=v2 -z`.
fn changed_files(status: &str) -> Vec<&str> {
    status
        .split('\0')
        .filter_map(|entry| {
            let fields = match entry.get(..2)? {
                "1 " => 9,
                "2 " => 10,
                "u " => 11,
                _ => return None,
            };
            entry.splitn(fields, ' ').nth(fields - 1)
        })
        .collect()
}

/// Everything local that a scan shows: HEAD, branches, worktrees, the addresses of `origin`, uncommitted changes to tracked
/// files, and the task, run log, manifest and prompt files. Two equal answers mean that a scan would find nothing new. Each git
/// query gets `secs`; the first that fails ends the look with its error, so a repository that hangs is given up on quickly.
pub fn fingerprint(root: &Path, data_dir: Option<&Path>, secs: u64) -> Result<String, String> {
    if !root.is_dir() {
        return Err("the folder is not there".into());
    }
    let mut parts = Vec::new();
    if root.join(".git").exists() {
        let ask = |args: &[&str]| -> Result<String, String> {
            let out = git::run_limited(root, args, secs, MAX_OUTPUT)
                .map_err(|e| format!("git {}: {e}", args[0]))?;
            if out.success {
                Ok(out.stdout)
            } else {
                Err(format!("git {}: {}", args[0], out.stderr.trim()))
            }
        };
        let status = ask(&[
            "status",
            "--porcelain=v2",
            "--branch",
            "--no-ahead-behind",
            "-uno",
            "-z",
        ])?;
        for file in changed_files(&status).into_iter().take(MAX_ENTRIES) {
            parts.push(stat(&root.join(file)));
        }
        parts.push(status);
        parts.push(ask(&[
            "for-each-ref",
            "--format=%(refname) %(objectname) %(symref)",
            "refs/heads",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/queue",
            // what a queue branch is merged into, or not
            "refs/remotes/origin/main",
            "refs/remotes/origin/master",
            "refs/remotes/origin/trunk",
            "refs/remotes/origin/develop",
        ])?);
        parts.push(ask(&["worktree", "list", "--porcelain"])?);
        let origin = scan::origin_config_within(root, secs)?;
        let address = origin
            .lines()
            .find_map(|l| l.strip_prefix("remote.origin.url "));
        // a shorthand of git's (`url.*.insteadOf`) is resolved as the scan does
        let resolved = address
            .filter(|a| crate::links::remote_slug(a).is_none())
            .and_then(|_| ask(&["remote", "get-url", "origin"]).ok());
        let mut jobs = scan::runner_job_branches(resolved.as_deref().or(address), data_dir);
        jobs.sort();
        parts.extend(jobs);
        parts.push(origin);
    }
    parts.extend(scan::agent_file_signals(root));
    parts.push(files_stamp(root, &scan::watched_files(root)));
    Ok(digest(&parts))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn git(dir: &Path, args: &[&str]) {
        let ok = std::process::Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@e.com"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "git {args:?}");
    }

    fn repo() -> (tempfile::TempDir, PathBuf) {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("repo");
        fs::create_dir(&root).unwrap();
        git(&root, &["init", "-q", "-b", "main"]);
        fs::write(root.join("ROADMAP.md"), "- [ ] One\n").unwrap();
        fs::write(root.join("code.txt"), "one\n").unwrap();
        git(&root, &["add", "."]);
        git(&root, &["commit", "-qm", "first"]);
        (t, root)
    }

    fn look(root: &Path) -> (String, String) {
        (peek(root), fingerprint(root, None, 20).unwrap())
    }

    #[test]
    fn looking_twice_gives_the_same_and_leaves_the_index_alone() {
        let (_t, root) = repo();
        let index = stat(&root.join(".git/index"));
        // the file's time moves but its content does not: git would refresh the index if it were allowed to
        fs::write(root.join("code.txt"), "one\n").unwrap();
        let first = look(&root);
        assert_eq!(first, look(&root));
        assert_eq!(index, stat(&root.join(".git/index")));
    }

    #[test]
    fn a_commit_a_branch_and_a_worktree_each_change_both_looks() {
        let (t, root) = repo();
        let mut last = look(&root);
        let tree = t.path().join("tree");
        let steps: [&[&str]; 5] = [
            &["commit", "-q", "--allow-empty", "-m", "second"],
            &["branch", "claude/new"],
            &[
                "worktree",
                "add",
                "-q",
                tree.to_str().unwrap(),
                "claude/new",
            ],
            &["checkout", "-q", "-b", "other"],
            &["branch", "-q", "-D", "main"],
        ];
        for step in steps {
            git(&root, step);
            let now = look(&root);
            assert_ne!(now.0, last.0, "peek after {step:?}");
            assert_ne!(now.1, last.1, "fingerprint after {step:?}");
            last = now;
        }
        git(
            &tree,
            &["commit", "-q", "--allow-empty", "-m", "in the worktree"],
        );
        let now = look(&root);
        assert_ne!(now.0, last.0);
        assert_ne!(now.1, last.1);
        // a worktree looks like its repository
        assert!(!peek(&tree).is_empty());
    }

    #[test]
    fn files_that_a_scan_reads_change_the_fingerprint() {
        let (_t, root) = repo();
        let mut last = fingerprint(&root, None, 20).unwrap();
        let mut changed = |what: &str| {
            let now = fingerprint(&root, None, 20).unwrap();
            assert_ne!(now, last, "{what}");
            last = now;
        };
        fs::write(root.join("ROADMAP.md"), "- [ ] One\n- [ ] Two\n").unwrap();
        changed("a task file");
        fs::write(root.join("code.txt"), "two\n").unwrap();
        changed("a tracked file");
        fs::write(root.join("code.txt"), "three\n").unwrap();
        changed("a tracked file that was already changed");
        fs::create_dir(root.join("docs")).unwrap();
        fs::write(root.join("docs/DEVLEAD_RUN.md"), "| a |\n").unwrap();
        changed("a new run log that is not tracked");
        fs::create_dir(root.join(".agentic")).unwrap();
        fs::write(root.join(".agentic/project.toml"), "schema = 1\n").unwrap();
        changed("the manifest");
        fs::write(root.join("CLAUDE.md"), "x").unwrap();
        changed("an agent file");
        git(
            &root,
            &["remote", "add", "origin", "https://github.com/a/b.git"],
        );
        changed("the address of origin");
        git(
            &root,
            &[
                "remote",
                "set-url",
                "--push",
                "origin",
                "https://github.com/a/c.git",
            ],
        );
        changed("the push address of origin");

        // nothing a scan shows
        fs::write(root.join("untracked.txt"), "x").unwrap();
        assert_eq!(fingerprint(&root, None, 20).unwrap(), last);
    }

    #[test]
    fn a_runner_job_changes_the_fingerprint() {
        let (t, root) = repo();
        git(
            &root,
            &["remote", "add", "origin", "https://github.com/A/B.git"],
        );
        let data = t.path().join("data");
        let before = fingerprint(&root, Some(&data), 20).unwrap();
        fs::create_dir_all(data.join("runner-worktrees/a/b/add-screen-j1a1")).unwrap();
        assert_ne!(fingerprint(&root, Some(&data), 20).unwrap(), before);
    }

    #[test]
    fn what_cannot_be_read_is_an_error_not_an_empty_answer() {
        let (_t, root) = repo();
        assert!(fingerprint(&root.join("gone"), None, 20).is_err());
        fs::write(root.join(".git/HEAD"), "nonsense").unwrap();
        assert!(fingerprint(&root, None, 20).is_err());
    }

    #[test]
    fn a_project_without_git_is_looked_at_by_its_files() {
        let t = tempfile::tempdir().unwrap();
        let before = fingerprint(t.path(), None, 20).unwrap();
        assert_eq!(peek(t.path()), "");
        fs::write(t.path().join("TODO.md"), "- [ ] One\n").unwrap();
        assert_ne!(fingerprint(t.path(), None, 20).unwrap(), before);
    }

    #[test]
    fn changed_files_are_read_from_every_kind_of_line() {
        let status = "# branch.oid abc\0\
            1 .M N... 100644 100644 100644 aa bb a file.txt\0\
            2 R. N... 100644 100644 100644 aa bb R100 new.txt\0old.txt\0\
            u UU N... 100644 100644 100644 100644 aa bb cc both.txt\0";
        assert_eq!(changed_files(status), ["a file.txt", "new.txt", "both.txt"]);
    }
}
