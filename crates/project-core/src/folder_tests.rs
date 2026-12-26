use super::*;
use crate::{scan_project, ScanOptions};
use std::fs;

struct Repo(tempfile::TempDir);

impl Repo {
    /// One commit on `main` with a roadmap, which the remote has too.
    fn new() -> Repo {
        let r = Repo(tempfile::tempdir().unwrap());
        r.git(&["init", "-q", "-b", "main"]);
        r.commit("ROADMAP.md", "- [ ] one\n- [ ] two\n");
        r.fetched("main");
        r
    }
    fn git(&self, args: &[&str]) -> String {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(self.0.path())
            .args(["-c", "user.name=t", "-c", "user.email=t@e.com"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {out:?}");
        String::from_utf8(out.stdout).unwrap()
    }
    fn commit(&self, file: &str, text: &str) {
        let at = self.0.path().join(file);
        fs::create_dir_all(at.parent().unwrap()).unwrap();
        fs::write(at, text).unwrap();
        self.git(&["add", "."]);
        self.git(&["commit", "-q", "-m", file]);
    }
    /// The remote's main is now at `commit`, as after a fetch.
    fn fetched(&self, commit: &str) {
        self.git(&["update-ref", "refs/remotes/origin/main", commit]);
        let main = "refs/remotes/origin/main";
        self.git(&["symbolic-ref", "refs/remotes/origin/HEAD", main]);
    }
    fn folder(&self) -> Option<Folder> {
        let path = self.0.path().to_str().unwrap();
        scan_project(path, &ScanOptions { use_gh: false })
            .unwrap()
            .folder
    }
}

fn found(behind: u32, newer: &[&str], unmerged: &[&str]) -> Option<Folder> {
    let own = |l: &[&str]| l.iter().map(|s| s.to_string()).collect();
    Some(Folder {
        behind,
        newer: own(newer),
        unmerged: own(unmerged),
        unknown: false,
    })
}

#[test]
fn a_folder_with_all_of_main_says_nothing() {
    let r = Repo::new();
    assert_eq!(r.folder(), None);
    // a branch with code of its own reads the same items
    r.git(&["checkout", "-q", "-b", "feat"]);
    r.commit("a.txt", "x");
    assert_eq!(r.folder(), None);
    // neither does work on main that was not pushed yet
    r.git(&["checkout", "-q", "main"]);
    r.commit("ROADMAP.md", "- [x] one\n- [ ] two\n");
    assert_eq!(r.folder(), None);
}

#[test]
fn a_folder_that_was_not_updated_names_the_trackers_that_are_newer() {
    let r = Repo::new();
    r.commit("a.txt", "x");
    r.fetched("main");
    r.git(&["reset", "-q", "--hard", "HEAD~1"]);
    assert_eq!(r.folder(), found(1, &[], &[]));
    r.git(&["reset", "-q", "--hard", "refs/remotes/origin/main"]);
    r.commit("ROADMAP.md", "- [x] one\n- [ ] two\n");
    // a tracker that is only there; and files that are no trackers here
    r.commit("docs/specs/new.md", "## Phases\n\n1. Build it\n");
    r.commit("archive/TODO.md", "- [ ] old\n");
    r.commit(".github/TODO.md", "- [ ] old\n");
    r.fetched("main");
    r.git(&["reset", "-q", "--hard", "HEAD~5"]);
    let newer = ["ROADMAP.md", "docs/specs/new.md"];
    assert_eq!(r.folder(), found(5, &newer, &[]));
    // the same without a branch
    r.git(&["checkout", "-q", "--detach"]);
    assert_eq!(r.folder(), found(5, &newer, &[]));
}

#[test]
fn work_merged_into_the_local_main_counts_too() {
    let r = Repo::new();
    r.git(&["checkout", "-q", "-b", "old"]);
    r.git(&["checkout", "-q", "main"]);
    r.commit("ROADMAP.md", "- [x] one\n- [ ] two\n");
    r.git(&["checkout", "-q", "old"]);
    assert_eq!(r.folder(), found(1, &["ROADMAP.md"], &[]));
    // without a remote as well
    r.git(&["symbolic-ref", "-d", "refs/remotes/origin/HEAD"]);
    r.git(&["update-ref", "-d", "refs/remotes/origin/main"]);
    assert_eq!(r.folder(), found(1, &["ROADMAP.md"], &[]));
}

#[test]
fn items_changed_on_another_branch_are_not_in_main_yet() {
    let r = Repo::new();
    r.git(&["checkout", "-q", "-b", "feat"]);
    r.commit("ROADMAP.md", "- [x] one\n- [ ] two\n");
    assert_eq!(r.folder(), found(0, &[], &["ROADMAP.md"]));
    // squash-merged: another commit with the same content
    r.git(&["checkout", "-q", "main"]);
    r.commit("ROADMAP.md", "- [x] one\n- [ ] two\n");
    // its own message, or the same second would make it the same commit
    r.git(&["commit", "-q", "--amend", "-m", "squashed (#1)"]);
    r.fetched("main");
    r.git(&["checkout", "-q", "feat"]);
    assert_eq!(r.folder(), found(1, &[], &[]));
    // and then changed again there
    r.git(&["checkout", "-q", "main"]);
    r.commit("ROADMAP.md", "- [x] one\n- [x] two\n");
    r.fetched("main");
    r.git(&["checkout", "-q", "feat"]);
    let both = ["ROADMAP.md"];
    assert_eq!(r.folder(), found(2, &both, &both));
}

#[test]
fn a_branch_without_common_history_is_not_called_the_same() {
    let r = Repo::new();
    r.git(&["checkout", "-q", "--orphan", "alone"]);
    r.commit("ROADMAP.md", "- [ ] something else\n");
    let f = r.folder().unwrap();
    assert_eq!((f.behind, f.unknown), (1, true));
    assert!(f.newer.is_empty() && f.unmerged.is_empty());
}

#[test]
fn a_file_that_the_manifest_lists_counts_before_it_has_rows() {
    let r = Repo::new();
    let list = "schema = 1\n\n[[trackers]]\npath = \"./docs/work.md\"\nkind = \"roadmap\"\n";
    r.commit(".agentic/project.toml", list);
    r.commit("docs/work.md", "# Work\n");
    r.commit("docs/work.md", "# Work\n\n- [ ] first\n");
    r.fetched("main");
    r.git(&["reset", "-q", "--hard", "HEAD~1"]);
    assert_eq!(r.folder(), found(1, &["docs/work.md"], &[]));
}

#[test]
fn a_folder_that_cannot_be_compared_says_nothing() {
    let t = tempfile::tempdir().unwrap();
    assert_eq!(read(t.path(), "main", None, &[]), None);
    let r = Repo(t);
    r.git(&["init", "-q", "-b", "main"]);
    assert_eq!(r.folder(), None);
}
