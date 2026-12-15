//! Worktree insight from `worktree-core`. Read-only: only `snapshot` is called, never anything from `worktree_core::actions`.
//! Core types are mapped into `model::WorktreeInfo` here so a change in the core breaks one function, not the frontend.

use crate::model::WorktreeInfo;
use worktree_core::git::{self, Worktree};

/// Map one core worktree. Links to intent (PR, items, ledger row) and live processes are filled in later, not here.
pub fn map(w: &Worktree) -> WorktreeInfo {
    WorktreeInfo {
        path: w.path.clone(),
        branch: w.branch.clone(),
        is_main: w.is_main,
        status: w.status.clone(),
        reasons: w.reasons.clone(),
        owner: w.owner.kind.clone(),
        dirty: w.dirty.staged + w.dirty.modified + w.dirty.untracked + w.dirty.conflicted,
        ahead: w.ahead,
        behind: w.behind,
        last_commit_ts: w.last_commit_ts,
        missing: w.missing,
        ignored_files: w.ignored_files.clone(),
        live: None,
        pr: None,
        pr_state: None,
        items: vec![],
        ledger_row: None,
    }
}

/// One `snapshot` of the repository at `path`, mapped. The main checkout comes first.
pub fn load(path: &str) -> Result<Vec<WorktreeInfo>, String> {
    let snap = git::snapshot(path)?;
    let mut list: Vec<WorktreeInfo> = snap.worktrees.iter().map(map).collect();
    list.sort_by_key(|w| !w.is_main);
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::process::Command;

    fn git(dir: &Path, args: &[&str]) {
        let o = Command::new("git").current_dir(dir).args(args).env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_SYSTEM", "/dev/null")
            .output().unwrap();
        assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    }

    fn commit(dir: &Path, file: &str, msg: &str, days_ago: i64) {
        std::fs::write(dir.join(file), msg).unwrap();
        git(dir, &["add", file]);
        let when = format!("{} +0000", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64 - days_ago * 86_400);
        let o = Command::new("git").current_dir(dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "-q", "-m", msg])
            .env("GIT_AUTHOR_DATE", &when).env("GIT_COMMITTER_DATE", &when).output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    }

    /// A repo with a bare "origin" so branches can have upstreams, and main pushed.
    fn repo() -> (tempfile::TempDir, std::path::PathBuf) {
        let t = tempfile::tempdir().unwrap();
        let origin = t.path().join("origin.git");
        let main = t.path().join("main");
        std::fs::create_dir_all(&origin).unwrap();
        std::fs::create_dir_all(&main).unwrap();
        git(&origin, &["init", "-q", "--bare", "-b", "main"]);
        git(&main, &["init", "-q", "-b", "main"]);
        commit(&main, "a.txt", "first", 40);
        commit(&main, "b.txt", "second", 1);
        git(&main, &["remote", "add", "origin", origin.to_str().unwrap()]);
        git(&main, &["push", "-q", "-u", "origin", "main"]);
        (t, main)
    }

    fn find<'a>(l: &'a [WorktreeInfo], branch: &str) -> &'a WorktreeInfo {
        l.iter().find(|w| w.branch.as_deref() == Some(branch)).unwrap_or_else(|| panic!("no worktree on {branch}: {l:#?}"))
    }

    #[test]
    fn maps_safe_dirty_unpushed_abandoned_and_missing_worktrees() {
        let (t, main) = repo();
        let wt = |name: &str| t.path().join(name);

        // SAFE: nothing new, nothing uncommitted.
        git(&main, &["worktree", "add", "-q", "-b", "safe", wt("safe").to_str().unwrap()]);
        // dirty: an uncommitted file.
        git(&main, &["worktree", "add", "-q", "-b", "dirty", wt("dirty").to_str().unwrap()]);
        std::fs::write(wt("dirty").join("new.txt"), "x").unwrap();
        // unpushed: a commit that exists nowhere else.
        git(&main, &["worktree", "add", "-q", "-b", "unpushed", wt("unpushed").to_str().unwrap()]);
        commit(&wt("unpushed"), "u.txt", "unpushed work", 1);
        // abandoned: clean, nothing of its own, and its last commit is 40 days old.
        git(&main, &["worktree", "add", "-q", "-b", "abandoned", wt("abandoned").to_str().unwrap(), "HEAD~1"]);
        // missing: the folder was deleted behind git's back.
        git(&main, &["worktree", "add", "-q", "-b", "gone", wt("gone").to_str().unwrap()]);
        std::fs::remove_dir_all(wt("gone")).unwrap();

        let list = load(main.to_str().unwrap()).unwrap();
        assert_eq!(list.len(), 6);
        assert!(list[0].is_main, "main checkout first");
        assert!(list.iter().filter(|w| w.is_main).count() == 1);

        let safe = find(&list, "safe");
        assert_eq!((safe.status.as_str(), safe.dirty, safe.ahead, safe.missing), ("SAFE", 0, 0, false));
        assert!(safe.live.is_none() && safe.pr.is_none() && safe.items.is_empty() && safe.ledger_row.is_none());

        let dirty = find(&list, "dirty");
        assert_eq!((dirty.status.as_str(), dirty.dirty), ("NEEDS COMMIT", 1));
        assert!(!dirty.reasons.is_empty());

        let unpushed = find(&list, "unpushed");
        assert!(!unpushed.reasons.is_empty(), "{unpushed:#?}");
        assert_eq!(unpushed.dirty, 0);
        assert_ne!(unpushed.status, "SAFE", "an unpushed commit must not read as safe: {unpushed:#?}");

        let abandoned = find(&list, "abandoned");
        assert_eq!(abandoned.status, "ABANDONED", "{abandoned:#?}");
        assert!(!abandoned.missing);

        let gone = find(&list, "gone");
        assert!(gone.missing, "{gone:#?}");
        assert_eq!(gone.status, "ABANDONED");
    }

    #[test]
    fn a_path_that_is_not_a_repository_is_an_error() {
        let t = tempfile::tempdir().unwrap();
        assert!(load(t.path().to_str().unwrap()).is_err());
    }
}
