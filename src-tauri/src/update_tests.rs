use super::*;
use std::process::Command;

fn sh(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@e.com",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

fn commit(dir: &Path, file: &str, text: &str) {
    std::fs::write(dir.join(file), text).unwrap();
    sh(dir, &["add", "."]);
    sh(dir, &["commit", "-q", "-m", file]);
}

/// A project that is one commit behind what it last fetched.
struct Fix {
    dir: tempfile::TempDir,
}

impl Fix {
    fn new() -> Fix {
        let f = Fix {
            dir: tempfile::tempdir().unwrap(),
        };
        let remote = f.dir.path().join("remote");
        std::fs::create_dir_all(&remote).unwrap();
        sh(&remote, &["init", "-q", "-b", "main"]);
        commit(&remote, "a.txt", "one\n");
        std::fs::create_dir(f.dir.path().join("scan")).unwrap();
        sh(
            f.dir.path(),
            &[
                "clone",
                "-q",
                "-c",
                "core.autocrlf=false",
                &remote.to_string_lossy(),
                &f.project().to_string_lossy(),
            ],
        );
        commit(&remote, "b.txt", "two\n");
        sh(&f.project(), &["fetch", "-q"]);
        f
    }
    fn remote(&self) -> PathBuf {
        self.dir.path().join("remote")
    }
    fn project(&self) -> PathBuf {
        self.dir.path().join("scan").join("own")
    }
    fn head(&self) -> String {
        sh(&self.project(), &["rev-parse", "HEAD"])
    }
    fn look(&self) -> Result<Incoming, String> {
        incoming(&self.project(), &settings_of(&self.project()))
    }
    fn apply(&self, shown: &Incoming) -> Result<usize, String> {
        forward(
            &self.project(),
            &shown.head,
            &shown.target,
            &settings_of(&self.project()),
            &|_| Ok(()),
        )
    }
    /// Looks, and expects a refusal that says this and moves nothing.
    fn refused(&self, words: &str) {
        let before = self.head();
        let e = self.look().unwrap_err();
        assert!(e.contains(words), "{e}");
        assert_eq!(self.head(), before);
    }
}

#[test]
fn a_branch_that_is_behind_moves_forward_and_its_files_with_it() {
    let f = Fix::new();
    std::fs::write(f.project().join("untracked.txt"), "mine\n").unwrap();
    let shown = f.look().unwrap();
    assert_eq!(
        (shown.branch.as_str(), shown.from.as_str()),
        ("main", "origin/main")
    );
    assert_eq!(shown.count, 1);
    assert!(shown.subjects[0].ends_with("b.txt"));
    assert_eq!(f.apply(&shown), Ok(1));
    assert_eq!(f.head(), shown.target);
    assert!(f.project().join("b.txt").is_file());
    assert!(f.project().join("untracked.txt").is_file());
    assert_eq!(f.look().unwrap().count, 0);
}

#[test]
fn uncommitted_changes_are_refused() {
    let f = Fix::new();
    std::fs::write(f.project().join("a.txt"), "edited\n").unwrap();
    f.refused("uncommitted changes");
    sh(&f.project(), &["add", "."]);
    f.refused("uncommitted changes");
}

#[test]
fn a_branch_with_its_own_commits_is_refused() {
    let f = Fix::new();
    commit(&f.project(), "own.txt", "x\n");
    f.refused("not a fast-forward");
}

#[test]
fn a_detached_head_and_a_branch_that_is_not_on_origin_are_refused() {
    let f = Fix::new();
    sh(
        &f.project(),
        &["switch", "-q", "-c", "only-here", "--no-track"],
    );
    f.refused("no origin/only-here");
    sh(&f.project(), &["switch", "-q", "--detach"]);
    f.refused("No branch is checked out");
}

#[test]
fn an_untracked_or_ignored_file_in_the_way_is_not_written_over() {
    for ignored in [false, true] {
        let f = Fix::new();
        if ignored {
            std::fs::write(f.project().join(".git/info/exclude"), "b.txt\n").unwrap();
        }
        std::fs::write(f.project().join("b.txt"), "mine\n").unwrap();
        let shown = f.look().unwrap();
        assert!(f.apply(&shown).unwrap_err().contains("in the way"));
        assert_eq!(f.head(), shown.head);
        assert_eq!(
            std::fs::read_to_string(f.project().join("b.txt")).unwrap(),
            "mine\n"
        );
    }
}

#[test]
fn only_what_was_shown_is_applied() {
    let f = Fix::new();
    let shown = f.look().unwrap();
    commit(&f.remote(), "c.txt", "three\n");
    sh(&f.project(), &["fetch", "-q"]);
    assert!(f.apply(&shown).unwrap_err().contains("changed since"));
    assert_eq!(f.head(), shown.head);
}

#[test]
fn nothing_moves_while_an_agent_is_working_there() {
    let f = Fix::new();
    let shown = f.look().unwrap();
    let got = forward(&f.project(), &shown.head, &shown.target, &[], &|_| {
        Err("An agent is working here.".into())
    });
    assert_eq!(got.unwrap_err(), "An agent is working here.");
    assert_eq!(f.head(), shown.head);
}

#[test]
fn a_configuration_or_files_that_would_run_a_program_are_refused() {
    let f = Fix::new();
    sh(&f.project(), &["config", "filter.x.smudge", "cat"]);
    f.refused("runs on its files");
    sh(&f.project(), &["config", "--unset", "filter.x.smudge"]);
    sh(&f.project(), &["config", "hook.x.command", "echo"]);
    f.refused("hooks");
    sh(&f.project(), &["config", "--unset", "hook.x.command"]);
    commit(&f.remote(), ".gitattributes", "*.bin filter=lfs\n");
    sh(&f.project(), &["fetch", "-q"]);
    f.refused("git filter");
}

#[test]
fn hooks_in_the_folder_do_not_run() {
    let f = Fix::new();
    let hook = f.project().join(".git/hooks/post-merge");
    std::fs::write(&hook, "#!/bin/sh\necho ran > ran.txt\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let shown = f.look().unwrap();
    f.apply(&shown).unwrap();
    assert!(!f.project().join("ran.txt").exists());
}

#[test]
fn only_a_project_of_the_saved_scan_is_updated() {
    let f = Fix::new();
    let data = f.dir.path().join("data");
    let path = f.project().to_string_lossy().into_owned();
    assert!(look(&data, &path).unwrap_err().contains("not saved"));
    std::fs::create_dir_all(&data).unwrap();
    let saved = settings::Settings {
        root: f.dir.path().join("scan").to_string_lossy().into_owned(),
        use_gh: false,
    };
    settings::write(&data, &saved).unwrap();
    let outside = f.remote().to_string_lossy().into_owned();
    assert!(look(&data, &outside)
        .unwrap_err()
        .contains("not one the current scan found"));
    assert_eq!(look(&data, &path).unwrap().count, 1);
}
