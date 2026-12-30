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

fn saw(i: &Incoming) -> Shown {
    Shown {
        branch: i.branch.clone(),
        from: i.from.clone(),
        head: i.head.clone(),
        target: i.target.clone(),
    }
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
            &saw(shown),
            &settings_of(&self.project()),
            &|_| Ok(true),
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
    let got = forward(&f.project(), &saw(&shown), &[], &|_| {
        Err("An agent is working here.".into())
    });
    assert_eq!(got.unwrap_err(), "An agent is working here.");
    assert_eq!(f.head(), shown.head);
}

#[test]
fn a_configuration_or_files_that_would_run_a_program_are_refused() {
    let f = Fix::new();
    sh(&f.project(), &["config", "filter.x.smudge", "cat"]);
    f.refused("program or hooks");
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
    let look = |path: &str| look(&data, path, &|_| Ok(false));
    assert!(look(&path).unwrap_err().contains("not saved"));
    std::fs::create_dir_all(&data).unwrap();
    let saved = settings::Settings {
        root: f.dir.path().join("scan").to_string_lossy().into_owned(),
        use_gh: false,
    };
    settings::write(&data, &saved).unwrap();
    let outside = f.remote().to_string_lossy().into_owned();
    assert!(look(&outside)
        .unwrap_err()
        .contains("not one the current scan found"));
    let found = look(&path).unwrap();
    assert_eq!((found.count, found.agents_unchecked), (1, true));
}

#[test]
fn another_branch_at_the_same_commit_is_not_moved() {
    let f = Fix::new();
    let shown = f.look().unwrap();
    sh(
        &f.project(),
        &["switch", "-q", "-c", "other", "--track", "origin/main"],
    );
    sh(&f.project(), &["reset", "-q", "--hard", &shown.head]);
    assert!(f.apply(&shown).unwrap_err().contains("changed since"));
    assert_eq!(f.head(), shown.head);
}

#[test]
fn signature_settings_of_the_repository_run_no_program() {
    let f = Fix::new();
    // a signed commit, without needing gpg to make one
    let plain = sh(&f.remote(), &["cat-file", "commit", "HEAD"]);
    let signed = plain.replacen(
        "\n\n",
        "\ngpgsig -----BEGIN PGP SIGNATURE-----\n \n x\n -----END PGP SIGNATURE-----\n\n",
        1,
    );
    let file = f.dir.path().join("signed");
    std::fs::write(&file, format!("{signed}\n")).unwrap();
    let id = sh(
        &f.remote(),
        &["hash-object", "-t", "commit", "-w", &file.to_string_lossy()],
    );
    sh(&f.remote(), &["update-ref", "refs/heads/main", &id]);
    sh(&f.project(), &["fetch", "-q"]);
    let ran = f.dir.path().join("ran");
    let program = f.dir.path().join("gpg.sh");
    let marker = ran.to_string_lossy().replace('\\', "/");
    std::fs::write(&program, format!("#!/bin/sh\necho ran > '{marker}'\n")).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let program = program.to_string_lossy().replace('\\', "/");
    sh(&f.project(), &["config", "gpg.program", &program]);
    sh(&f.project(), &["config", "log.showSignature", "true"]);
    sh(&f.project(), &["config", "merge.verifySignatures", "true"]);
    let shown = f.look().unwrap();
    assert_eq!(f.apply(&shown), Ok(1));
    assert!(!ran.exists());
}

#[test]
fn attributes_that_cannot_be_read_are_refused() {
    let f = Fix::new();
    commit(&f.remote(), ".gitattributes", "*.txt text\n");
    sh(&f.project(), &["fetch", "-q"]);
    let id = sh(&f.project(), &["rev-parse", "origin/main:.gitattributes"]);
    let object = f
        .project()
        .join(".git/objects")
        .join(&id[..2])
        .join(&id[2..]);
    let mut may = std::fs::metadata(&object).unwrap().permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    may.set_readonly(false);
    std::fs::set_permissions(&object, may).unwrap();
    std::fs::remove_file(&object).unwrap();
    f.refused("could not read");
}

#[test]
fn hooks_of_a_worktrees_own_configuration_are_refused() {
    let f = Fix::new();
    let tree = f.dir.path().join("scan").join("tree");
    let path = tree.to_string_lossy().into_owned();
    sh(
        &f.project(),
        &["worktree", "add", "-q", "-b", "tree", &path, "origin/main"],
    );
    sh(
        &f.project(),
        &["config", "extensions.worktreeConfig", "true"],
    );
    sh(&tree, &["config", "--worktree", "hook.x.command", "echo"]);
    let e = incoming(&tree, &[]).unwrap_err();
    assert!(e.contains("hooks"), "{e}");
}

#[test]
fn a_refusal_of_the_repository_speaks_of_pulling() {
    let f = Fix::new();
    let head = f.head();
    std::fs::write(f.project().join(".git/shallow"), format!("{head}\n")).unwrap();
    let e = f.look().unwrap_err();
    assert!(e.contains("does not pull"), "{e}");
    assert!(!e.contains("fetch"), "{e}");
}

#[test]
fn a_lock_is_not_blamed_on_an_untracked_file_alone_and_a_time_limit_is_said() {
    let f = Fix::new();
    let shown = f.look().unwrap();
    std::fs::write(f.project().join(".git/index.lock"), "").unwrap();
    assert!(f.apply(&shown).unwrap_err().contains("lock file"));
    assert_eq!(f.head(), shown.head);
    assert!(stopped(true).contains("partly updated"));
}

#[test]
fn an_agent_in_this_checkout_is_found_and_one_in_another_worktree_is_not() {
    let f = Fix::new();
    let tree = f.project().join("wt");
    let path = tree.to_string_lossy().into_owned();
    sh(&f.project(), &["worktree", "add", "-q", "-b", "wt", &path]);
    let dir = f.project();
    let places = sessions::places(&dir.to_string_lossy());
    let session = |cwd: &Path| Session {
        pid: 1,
        cwd: cwd.to_string_lossy().into_owned(),
        name: String::new(),
        session_id: String::new(),
        started_at_ms: 0,
        status: "idle".into(),
        waiting_for: None,
    };
    let process = |cwd: &Path, label: &str| Proc {
        pid: 2,
        command: label.to_ascii_lowercase(),
        cwd: cwd.to_string_lossy().into_owned(),
        kind: "agent".into(),
        label: label.into(),
    };
    let look = |s: Option<&[Session]>, p: Option<&[Proc]>| {
        working(&dir, &places, &Ok(s.map(<[Session]>::to_vec)), p)
    };
    let busy = Err(BUSY.to_string());
    assert_eq!(look(Some(&[session(&dir)]), None), busy);
    // also with worktrees inside the folder
    assert_eq!(look(Some(&[]), Some(&[process(&dir, "Codex")])), busy);
    assert_eq!(
        look(Some(&[session(&tree)]), Some(&[process(&tree, "Codex")])),
        Ok(true)
    );
    // Claude Code among the processes counts only when its sessions cannot be listed
    let claude = [process(&dir, "Claude Code")];
    assert_eq!(look(None, Some(&claude)), busy);
    assert_eq!(look(Some(&[]), Some(&claude)), Ok(true));
    assert_eq!(look(Some(&[]), None), Ok(false));
    // a list that fails does not block the pull: the processes are looked at, and the check counts as incomplete
    let failed = Err("unknown command".to_string());
    assert_eq!(working(&dir, &places, &failed, Some(&[])), Ok(false));
    assert_eq!(working(&dir, &places, &failed, Some(&claude)), busy);
}

#[test]
fn a_filter_at_the_top_is_seen_from_a_folder_below() {
    let f = Fix::new();
    commit(&f.remote(), ".gitattributes", "*.bin filter=lfs\n");
    std::fs::create_dir(f.remote().join("app")).unwrap();
    commit(&f.remote(), "app/c.txt", "three\n");
    sh(&f.project(), &["fetch", "-q"]);
    let below = f.project().join("app");
    std::fs::create_dir(&below).unwrap();
    let e = incoming(&below, &settings_of(&below)).unwrap_err();
    assert!(e.contains("git filter"), "{e}");
}
