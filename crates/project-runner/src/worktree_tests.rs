//! Temporary real git repositories stand in for GitHub. Nothing here touches the network or a real `gh`.

use super::*;
use crate::settings;
use project_core::queue::{branch_names_item, job_slug};
use project_core::{Item, Kind, Source, State as ItemState};

const REPO: &str = "owner/name";
const ITEM: &str = "**C3** Add the job worktrees: café, `rm -rf $(x)` and ../../etc";
const SLUG: &str = "add-the-job-worktrees-and-etc-j1a1";

fn item(text: &str) -> Item {
    Item {
        id: "i1".into(),
        text: text.into(),
        state: ItemState::Todo,
        kind: Kind::Checkbox,
        file: "ROADMAP.md".into(),
        line: 1,
        section: String::new(),
        refs: vec![],
        tag: None,
        hash: String::new(),
        row_id: None,
        full_text: None,
        depends: None,
        bare: None,
        source: Source {
            name: text.into(),
            ..Default::default()
        },
        done_when: None,
    }
}

#[test]
fn a_job_branch_holds_the_item_it_was_named_after() {
    let branch = format!("{PREFIX}{SLUG}");
    assert!(branch_names_item(&branch, &item(ITEM)));
}

fn git(dir: &Path, args: &[&str]) -> String {
    let o = Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@e.com"])
        .args(["-c", "commit.gpgsign=false", "-c", "core.hooksPath=none"])
        .args(args)
        .output()
        .unwrap();
    assert!(
        o.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

struct World {
    _tmp: tempfile::TempDir,
    remote: PathBuf,
    data: PathBuf,
    enabled: Enabled,
}

impl World {
    fn new() -> World {
        let tmp = tempfile::tempdir().unwrap();
        let root = PathBuf::from(shown(tmp.path()));
        let remote = root.join("remote");
        let data = root.join("data");
        fs::create_dir_all(&remote).unwrap();
        fs::create_dir_all(&data).unwrap();
        git(&remote, &["init", "-q", "-b", "main"]);
        git(&remote, &["config", "core.autocrlf", "false"]);
        fs::write(remote.join(".gitattributes"), "*.txt filter=evil\n").unwrap();
        fs::write(remote.join("a.txt"), "one\n").unwrap();
        fs::write(remote.join(".gitignore"), ".env\n").unwrap();
        git(&remote, &["add", "."]);
        git(&remote, &["commit", "-qm", "first"]);
        fs::write(
            settings::settings_file(&data),
            format!(r#"{{"enabled":true,"repositories":["{REPO}"]}}"#),
        )
        .unwrap();
        let enabled = settings::load(&data).unwrap();
        World {
            _tmp: tmp,
            remote,
            data,
            enabled,
        }
    }

    fn origin(&self) -> Origin {
        Origin {
            url: shown(&self.remote),
            protocol: "file",
            auth: Vec::new(),
        }
    }

    fn create(&self, job: &Job) -> Result<JobWorktree, Refused> {
        create_from(&self.enabled, &self.data, job, ITEM, &self.origin())
    }

    fn clean(&self, job: &Job) -> Result<Vec<Cleaned>, Refused> {
        clean_up_from(&self.enabled, &self.data, job, &self.origin())
    }

    fn clones(&self) -> PathBuf {
        self.data.join("runner-clones").join("owner").join("name")
    }

    fn trees(&self) -> PathBuf {
        self.data
            .join("runner-worktrees")
            .join("owner")
            .join("name")
    }

    /// Commit `n` files in the worktree and bring the branch to the remote, as a push would.
    fn work(&self, w: &JobWorktree, n: usize) {
        for i in 0..n {
            fs::write(w.path.join(format!("w{i}.md")), "work\n").unwrap();
            git(&w.path, &["add", "."]);
            git(&w.path, &["commit", "-qm", &format!("work {i}")]);
        }
        let refspec = format!("{0}:{0}", w.branch);
        git(&self.remote, &["fetch", "-q", &shown(&w.clone), &refspec]);
    }

    fn merge(&self, w: &JobWorktree) {
        git(
            &self.remote,
            &["merge", "-q", "--no-ff", "-m", "merge", &w.branch],
        );
    }
}

fn launching() -> Job {
    Job {
        id: 1,
        repository: REPO.into(),
        item_id: "i1".into(),
        state: State::Launching,
        attempts: 1,
        pr: None,
        merged: false,
        created_at: 0,
        updated_at: 0,
    }
}

fn merged() -> Job {
    Job {
        state: State::Done,
        merged: true,
        ..launching()
    }
}

fn branches(clone: &Path) -> String {
    git(clone, &["branch", "--list", "queue/*"])
}

#[test]
fn a_slug_is_built_from_plain_words_and_capped() {
    assert_eq!(
        job_slug(ITEM).as_deref(),
        Some("add-the-job-worktrees-and-etc")
    );
    assert_eq!(job_slug("Fix it"), None, "one usable word");
    assert_eq!(job_slug("añadir más"), None);
    assert_eq!(job_slug("--upload-pack=x; y"), Some("upload-pack".into()));
    let long = job_slug(&format!("{} tail words here", "x".repeat(200))).unwrap();
    assert_eq!(long, "tail-words-here");
    assert!(job_slug(&"abcdefghij ".repeat(50)).unwrap().len() <= 48);
    assert!(is_of_job(SLUG, 1));
    for other in ["x-j11a1", "x-j1a", "j1a1", "x-j1a1b", "X-j1a1", "x/y-j1a1"] {
        assert!(!is_of_job(other, 1), "{other}");
    }
}

#[test]
fn the_clone_comes_from_github_over_https_only() {
    let o = Origin::github(REPO, &Token::parse("test_token_0000000000000000").unwrap());
    assert_eq!(o.url, "https://github.com/owner/name.git");
    assert_eq!(o.protocol, "https");
}

#[test]
fn git_runs_without_the_machines_configuration_or_hooks() {
    let c = command(Path::new("."), "https").unwrap();
    let env = |name: &str| {
        c.get_envs()
            .find(|(k, _)| *k == name)
            .and_then(|(_, v)| v.map(|v| v.to_string_lossy().into_owned()))
    };
    assert_eq!(env("GIT_CONFIG_GLOBAL").as_deref(), Some(NULL_DEVICE));
    assert_eq!(env("GIT_CONFIG_NOSYSTEM").as_deref(), Some("1"));
    assert_eq!(env("GIT_ALLOW_PROTOCOL").as_deref(), Some("https"));
    let args: Vec<_> = c.get_args().map(|a| a.to_string_lossy()).collect();
    assert!(args.contains(&format!("core.hooksPath={NULL_DEVICE}").into()));
    assert!(args.contains(&"core.fsmonitor=false".into()));
}

#[test]
fn a_job_gets_a_fresh_worktree_from_the_up_to_date_default_branch() {
    let w = World::new();
    let first = w.create(&launching()).unwrap();
    assert_eq!(first.branch, format!("queue/{SLUG}"));
    assert_eq!(first.default_branch, "main");
    assert_eq!(first.clone, w.clones().join("j1"));
    assert_eq!(first.path, w.trees().join(SLUG));
    assert_eq!(
        fs::read_to_string(first.path.join("a.txt")).unwrap(),
        "one\n"
    );
    assert!(!first.path.join(".env").exists());

    // the next one starts from what the remote has now
    fs::write(w.remote.join("b.md"), "two").unwrap();
    git(&w.remote, &["add", "."]);
    git(&w.remote, &["commit", "-qm", "second"]);
    let second = w
        .create(&Job {
            attempts: 2,
            ..launching()
        })
        .unwrap();
    assert_eq!(second.base, git(&w.remote, &["rev-parse", "main"]));
    assert!(second.path.join("b.md").exists());
    open_clone(&w.clones(), "j1").unwrap();
}

#[test]
fn a_row_whose_short_text_has_no_words_still_gets_a_branch() {
    let w = World::new();
    let origin = w.origin();
    let made = create_from(&w.enabled, &w.data, &launching(), "A1 — P1", &origin).unwrap();
    assert!(made.branch.starts_with("queue/item-"), "{}", made.branch);
    assert!(branch_names_item(&made.branch, &item("A1 — P1")));
    assert!(!branch_names_item(&made.branch, &item("A2 — P1")));
    assert!(made.path.is_dir());
}

#[test]
fn clean_start_checks_refuse() {
    let w = World::new();
    let off = Job {
        repository: "owner/other".into(),
        ..launching()
    };
    let why = w.create(&off).unwrap_err().0;
    assert!(why.contains("not on the runner's list"), "{why}");
    let queued = Job {
        state: State::Queued,
        ..launching()
    };
    assert!(w.create(&queued).unwrap_err().0.contains("launching"));
    let origin = w.origin();
    let relative = Path::new("data");
    assert!(create_from(&w.enabled, relative, &launching(), ITEM, &origin).is_err());
    assert!(!w.clones().exists(), "nothing was cloned");

    // an existing folder
    let taken = w.trees().join(SLUG);
    fs::create_dir_all(&taken).unwrap();
    let why = w.create(&launching()).unwrap_err().0;
    assert!(why.contains("already exists"), "{why}");
    fs::remove_dir(&taken).unwrap();

    // an existing branch, on the remote or in the clone
    let branch = format!("queue/{SLUG}");
    git(&w.remote, &["branch", &branch]);
    let why = w.create(&launching()).unwrap_err().0;
    assert!(why.contains("already exists"), "{why}");
    assert!(!taken.exists());
    git(&w.remote, &["branch", "-D", &branch]);
    git(&w.clones().join("j1"), &["branch", &branch, "HEAD"]);
    let why = w.create(&launching()).unwrap_err().0;
    assert!(why.contains("already exists"), "{why}");
    assert!(!taken.exists());
}

#[test]
fn an_old_git_is_refused() {
    for ok in [
        "git version 2.41.0\n",
        "git version 2.50.1 (Apple Git-155)",
        "git version 3.0.0",
    ] {
        new_enough(ok).unwrap();
    }
    for old in [
        "git version 2.40.9",
        "git version 1.99.0",
        "git version 2",
        "nonsense",
    ] {
        assert!(new_enough(old).unwrap_err().0.contains("2.41"), "{old}");
    }
}

#[test]
fn only_small_plain_files_are_read() {
    let t = tempfile::tempdir().unwrap();
    let file = t.path().join("f");
    fs::write(&file, "gitdir: x").unwrap();
    assert_eq!(read_small(&file).as_deref(), Some("gitdir: x"));
    fs::write(&file, "x".repeat(SMALL as usize + 1)).unwrap();
    assert_eq!(read_small(&file), None);
    assert_eq!(read_small(t.path()), None);
    #[cfg(unix)]
    {
        let link = t.path().join("l");
        std::os::unix::fs::symlink("/dev/zero", &link).unwrap();
        assert_eq!(read_small(&link), None);
    }
}

#[cfg(unix)]
#[test]
fn a_path_keeps_bytes_that_are_not_utf8() {
    use std::os::unix::ffi::OsStrExt;
    let p = path_of(b"sub\xff").unwrap();
    assert_eq!(p.as_os_str().as_bytes(), b"sub\xff");
}

#[test]
fn a_failed_clone_leaves_nothing_that_blocks_the_next_try() {
    let w = World::new();
    let gone = Origin {
        auth: Vec::new(),
        url: shown(&w.data.join("no-such-repository")),
        protocol: "file",
    };
    assert!(create_from(&w.enabled, &w.data, &launching(), ITEM, &gone).is_err());
    assert_eq!(fs::read_dir(w.clones()).unwrap().count(), 0);
    // nor does what an interrupted try left behind
    fs::create_dir(w.clones().join(format!("j1~new-{}", std::process::id()))).unwrap();
    w.create(&launching()).unwrap();
}

/// A gitlink in the index with a repository checked out at it.
fn add_submodule(dir: &Path, name: &Path) {
    let head = git(dir, &["rev-parse", "HEAD"]);
    let o = Command::new("git")
        .current_dir(dir)
        .args(["update-index", "--add", "--cacheinfo", "160000", &head])
        .arg(name)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    fs::create_dir(dir.join(name)).unwrap();
    git(&dir.join(name), &["init", "-q"]);
}

#[test]
fn a_checked_out_submodule_stops_cleanup() {
    let w = World::new();
    let made = w.create(&launching()).unwrap();
    add_submodule(&made.path, Path::new("sub"));
    let out = w.clean(&merged()).unwrap();
    assert!(
        !out[0].worktree_removed && !out[0].branch_removed,
        "{out:?}"
    );
    let why = out[0].kept.as_deref().unwrap();
    assert!(why.contains("submodule"), "{why}");
}

#[cfg(target_os = "linux")]
#[test]
fn a_submodule_with_a_non_utf8_name_is_seen() {
    use std::os::unix::ffi::OsStrExt;
    let w = World::new();
    let made = w.create(&launching()).unwrap();
    add_submodule(
        &made.path,
        Path::new(std::ffi::OsStr::from_bytes(b"sub\xff")),
    );
    let why = check_worktree(&made.clone, &made.path, &w.origin())
        .unwrap_err()
        .0;
    assert!(why.contains("submodule"), "{why}");
}

/// `worktree-core` runs `git status` in every worktree of a clone, so one bad attempt keeps them all.
#[cfg(unix)]
#[test]
fn code_in_another_attempts_worktree_never_runs_during_cleanup() {
    for kind in ["replaced .git", "submodule", "stranger"] {
        let w = World::new();
        let first = w.create(&launching()).unwrap();
        let second = w
            .create(&Job {
                attempts: 2,
                ..launching()
            })
            .unwrap();
        w.work(&second, 1);
        w.merge(&second);
        let marker = w.data.with_file_name("ran");
        let clean = format!("echo x >> '{}'; cat", marker.display());
        let hostile = match kind {
            "replaced .git" => {
                fs::remove_file(first.path.join(".git")).unwrap();
                git(&first.path, &["init", "-q"]);
                first.path.clone()
            }
            "submodule" => {
                add_submodule(&first.path, Path::new("sub"));
                first.path.join("sub")
            }
            _ => {
                let elsewhere = w.data.with_file_name("elsewhere");
                let shown = shown(&elsewhere);
                git(
                    &first.clone,
                    &["worktree", "add", "-q", "--detach", &shown, &first.base],
                );
                fs::remove_file(elsewhere.join(".git")).unwrap();
                git(&elsewhere, &["init", "-q"]);
                elsewhere
            }
        };
        git(&hostile, &["config", "filter.evil.clean", &clean]);
        fs::write(hostile.join(".gitattributes"), "*.txt filter=evil\n").unwrap();
        fs::write(hostile.join("x.txt"), "x\n").unwrap();
        git(&hostile, &["-c", "filter.evil.clean=cat", "add", "."]);
        // a changed time makes git status run the filter again
        fs::write(hostile.join("x.txt"), "y\n").unwrap();
        let _ = fs::remove_file(&marker);

        let out = w.clean(&merged()).unwrap();
        assert!(!marker.exists(), "{kind}");
        assert!(
            out.iter().all(|c| !c.worktree_removed && !c.branch_removed),
            "{kind} {out:?}"
        );
        assert!(out.iter().all(|c| c.kept.is_some()), "{kind} {out:?}");
        assert!(second.path.exists(), "{kind}");
    }
}

#[cfg(unix)]
#[test]
fn a_program_running_in_any_worktree_keeps_them_all() {
    let w = World::new();
    let first = w.create(&launching()).unwrap();
    let second = w
        .create(&Job {
            attempts: 2,
            ..launching()
        })
        .unwrap();
    w.work(&second, 1);
    w.merge(&second);
    let mut running = Command::new("sleep")
        .arg("60")
        .current_dir(&first.path)
        .spawn()
        .unwrap();
    let out = w.clean(&merged());
    let _ = running.kill();
    let _ = running.wait();
    let out = out.unwrap();
    assert!(
        out.iter().all(|c| !c.worktree_removed && !c.branch_removed),
        "{out:?}"
    );
    assert!(second.path.exists());
}

#[cfg(unix)]
#[test]
fn a_link_in_the_runners_folders_is_refused() {
    for link in ["runner-clones", "runner-worktrees"] {
        let w = World::new();
        let elsewhere = w.data.with_file_name("elsewhere");
        fs::create_dir(&elsewhere).unwrap();
        std::os::unix::fs::symlink(&elsewhere, w.data.join(link)).unwrap();
        assert!(w.create(&launching()).unwrap_err().0.contains("link"));
        assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0, "{link}");
    }
    // a dangling link where the worktree would go
    let w = World::new();
    fs::create_dir_all(w.trees()).unwrap();
    std::os::unix::fs::symlink(w.data.with_file_name("nowhere"), w.trees().join(SLUG)).unwrap();
    assert!(w
        .create(&launching())
        .unwrap_err()
        .0
        .contains("already exists"));
}

#[test]
fn a_changed_config_or_an_added_hook_stops_all_further_use() {
    for tamper in ["config", "hook", "attributes", "seal"] {
        let w = World::new();
        let made = w.create(&launching()).unwrap();
        let dot_git = made.clone.join(".git");
        match tamper {
            "config" => {
                git(&made.path, &["config", "core.fsmonitor", "touch ran"]);
            }
            "hook" => {
                fs::create_dir_all(dot_git.join("hooks")).unwrap();
                fs::write(dot_git.join("hooks/post-checkout"), "#!/bin/sh\n").unwrap();
            }
            "attributes" => {
                fs::create_dir_all(dot_git.join("info")).unwrap();
                fs::write(dot_git.join("info/attributes"), "* filter=x\n").unwrap();
            }
            _ => fs::remove_file(w.clones().join("j1~seal")).unwrap(),
        }
        let again = w.create(&Job {
            attempts: 2,
            ..launching()
        });
        assert!(again.is_err(), "{tamper}");
        assert!(w.clean(&merged()).is_err(), "{tamper}");
        assert!(made.path.exists(), "{tamper}");
    }
}

#[test]
fn a_worktree_whose_git_file_was_replaced_is_left_alone() {
    let w = World::new();
    let made = w.create(&launching()).unwrap();
    fs::remove_file(made.path.join(".git")).unwrap();
    git(&made.path, &["init", "-q"]);
    let out = w.clean(&merged()).unwrap();
    assert!(
        !out[0].worktree_removed && !out[0].branch_removed,
        "{out:?}"
    );
    let why = out[0].kept.as_deref().unwrap();
    assert!(why.contains("no longer a plain worktree"), "{why}");
    assert!(made.path.exists());
}

#[test]
fn cleanup_needs_a_merge_and_the_allow_list() {
    let w = World::new();
    let made = w.create(&launching()).unwrap();
    assert!(w.clean(&launching()).is_err());
    let unmerged = Job {
        merged: false,
        ..merged()
    };
    assert!(w.clean(&unmerged).is_err());
    let off = Job {
        repository: "owner/other".into(),
        ..merged()
    };
    assert!(w.clean(&off).is_err());
    assert!(made.path.exists());
}

/// The clone's HEAD stays where the clone left it, so `git branch -d` refuses even a merged branch, and the
/// merged pull request is its proof. Where running programs cannot be listed, everything stays.
#[cfg(unix)]
#[test]
fn a_merged_job_is_cleaned_up_through_worktree_core() {
    let Some(answer) = fake_gh("a_merged_job_is_cleaned_up_through_worktree_core") else {
        return;
    };
    let w = World::new();
    let made = w.create(&launching()).unwrap();
    w.work(&made, 2);
    w.merge(&made);
    fs::write(&answer, pr(&git(&made.path, &["rev-parse", "HEAD"]))).unwrap();
    let out = w.clean(&merged()).unwrap();
    assert_eq!(out.len(), 1);
    if !proc::available() {
        assert!(!out[0].worktree_removed && made.path.exists(), "{out:?}");
        return;
    }
    assert!(out[0].worktree_removed && out[0].branch_removed, "{out:?}");
    assert!(out[0].kept.is_none() && !out[0].undo.is_empty(), "{out:?}");
    assert!(!made.path.exists());
    assert_eq!(branches(&made.clone), "");
    assert_eq!(w.clean(&merged()).unwrap(), vec![]);
}

/// Without that proof the branch stays, with its commits, and a later cleanup can still remove it.
#[cfg(unix)]
#[test]
fn a_merged_branch_stays_until_the_pull_request_proves_it() {
    let Some(answer) = fake_gh("a_merged_branch_stays_until_the_pull_request_proves_it") else {
        return;
    };
    if !proc::available() {
        return;
    }
    let w = World::new();
    let made = w.create(&launching()).unwrap();
    w.work(&made, 1);
    w.merge(&made);
    let tip = git(&made.path, &["rev-parse", "HEAD"]);
    fs::write(&answer, "[]").unwrap();
    let out = w.clean(&merged()).unwrap();
    assert!(out[0].worktree_removed && !out[0].branch_removed, "{out:?}");
    assert!(out[0].kept.is_some(), "{out:?}");
    assert!(branches(&made.clone).contains(SLUG));

    fs::write(&answer, pr(&tip)).unwrap();
    let out = w.clean(&merged()).unwrap();
    assert!(out[0].branch_removed, "{out:?}");
    assert_eq!(branches(&made.clone), "");
}

fn head_of(clone: &Path) -> (String, String) {
    (
        git(clone, &["symbolic-ref", "HEAD"]),
        git(clone, &["symbolic-ref", "refs/remotes/origin/HEAD"]),
    )
}

/// The runner fetches, but changes neither the clone's HEAD nor `origin/HEAD`, and prunes nothing.
#[test]
fn updating_the_clone_only_adds_and_moves_what_it_fetches() {
    let w = World::new();
    git(&w.remote, &["branch", "gone"]);
    let first = w.create(&launching()).unwrap();
    let before = head_of(&first.clone);
    assert_eq!(before.0, "refs/heads/main");
    assert_eq!(before.1, "refs/remotes/origin/main");
    let start = git(&first.clone, &["rev-parse", "HEAD"]);

    git(&w.remote, &["branch", "-D", "gone"]);
    fs::write(w.remote.join("b.md"), "two").unwrap();
    git(&w.remote, &["add", "."]);
    git(&w.remote, &["commit", "-qm", "second"]);
    let second = w
        .create(&Job {
            attempts: 2,
            ..launching()
        })
        .unwrap();
    w.clean(&merged()).unwrap();

    assert_eq!(second.base, git(&w.remote, &["rev-parse", "main"]));
    assert_eq!(head_of(&first.clone), before);
    assert_eq!(git(&first.clone, &["rev-parse", "HEAD"]), start);
    git(&first.clone, &["rev-parse", "refs/remotes/origin/gone"]);
}

/// `worktree-core` proves against what `origin/HEAD` names, which the runner does not rewrite. When that is
/// no longer the remote's default branch, nothing is done: the old branch's ref is still there, unpruned.
#[test]
fn a_changed_or_unknown_default_branch_keeps_everything() {
    for kind in ["switched", "renamed", "no origin/HEAD", "detached remote"] {
        let w = World::new();
        let made = w.create(&launching()).unwrap();
        w.work(&made, 1);
        w.merge(&made);
        match kind {
            "switched" => {
                git(&w.remote, &["checkout", "-q", "-b", "next"]);
            }
            "renamed" => {
                git(&w.remote, &["branch", "-m", "main", "next"]);
            }
            "no origin/HEAD" => {
                git(
                    &made.clone,
                    &["symbolic-ref", "--delete", "refs/remotes/origin/HEAD"],
                );
            }
            _ => {
                git(&w.remote, &["checkout", "-q", "--detach"]);
            }
        }
        let why = w.clean(&merged()).unwrap_err().0;
        assert!(why.contains("default branch"), "{kind}: {why}");
        let again = w.create(&Job {
            attempts: 2,
            ..launching()
        });
        assert!(again.unwrap_err().0.contains("default branch"), "{kind}");
        assert!(made.path.join("w0.md").exists(), "{kind}");
        assert!(branches(&made.clone).contains(SLUG), "{kind}");
    }
}

/// Neither a default branch that was rewound after the clone saw the merge, nor the ref left of a job branch
/// that was deleted on the remote, proves anything.
#[test]
fn what_the_remote_took_back_proves_nothing() {
    for kind in ["rewound", "deleted branch"] {
        let w = World::new();
        let made = w.create(&launching()).unwrap();
        w.work(&made, 1);
        let before = git(&w.remote, &["rev-parse", "main"]);
        if kind == "rewound" {
            w.merge(&made);
        }
        w.create(&Job {
            attempts: 2,
            ..launching()
        })
        .unwrap();
        if kind == "rewound" {
            git(&w.remote, &["reset", "-q", "--hard", &before]);
        } else {
            git(&w.remote, &["branch", "-D", &made.branch]);
        }
        let out = w.clean(&merged()).unwrap();
        let first = out.iter().find(|c| c.branch == made.branch).unwrap();
        assert!(
            !first.worktree_removed && !first.branch_removed,
            "{kind} {out:?}"
        );
        assert!(made.path.join("w0.md").exists(), "{kind}");
        assert!(branches(&made.clone).contains(SLUG), "{kind}");
    }
}

#[test]
fn cleanup_keeps_what_is_not_proven_safe() {
    // uncommitted work, an ignored .env, and commits that reached no default branch
    for kind in ["dirty", "env", "unmerged"] {
        let w = World::new();
        let made = w.create(&launching()).unwrap();
        w.work(&made, 1);
        if kind != "unmerged" {
            w.merge(&made);
        }
        match kind {
            "dirty" => fs::write(made.path.join("new.md"), "work").unwrap(),
            "env" => fs::write(made.path.join(".env"), "A=1").unwrap(),
            _ => {}
        }
        let out = w.clean(&merged()).unwrap();
        assert!(
            !out[0].worktree_removed && !out[0].branch_removed,
            "{kind} {out:?}"
        );
        assert!(out[0].kept.is_some(), "{kind}");
        assert!(made.path.join("w0.md").exists(), "{kind}");
        assert!(branches(&made.clone).contains(SLUG), "{kind}");
        // and the worktree is still on its branch
        let head = git(&made.path, &["symbolic-ref", "--short", "HEAD"]);
        assert_eq!(head, made.branch, "{kind}");
    }
}

/// Runs the named test of this binary again with its own environment, so nothing changes for the others.
#[cfg(unix)]
fn in_child(test: &str, env: &[(&str, std::ffi::OsString)]) {
    let out = Command::new(std::env::current_exe().unwrap())
        .args([
            &format!("worktree::tests::{test}"),
            "--exact",
            "--nocapture",
        ])
        .envs(env.iter().map(|(k, v)| (k, v)))
        .env("RUNNER_TEST_CHILD", "1")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success() && text.contains("1 passed"),
        "{text}{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[cfg(unix)]
fn write_program(path: &Path, text: &str) {
    use std::os::unix::fs::PermissionsExt;
    fs::write(path, text).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(unix)]
#[test]
fn a_hostile_global_config_runs_nothing_at_checkout() {
    if std::env::var_os("RUNNER_TEST_CHILD").is_some() {
        let w = World::new();
        let made = w.create(&launching()).unwrap();
        assert_eq!(
            fs::read_to_string(made.path.join("a.txt")).unwrap(),
            "one\n"
        );
        return;
    }
    let t = tempfile::tempdir().unwrap();
    let marker = t.path().join("ran");
    let hooks = t.path().join("hooks");
    fs::create_dir(&hooks).unwrap();
    let script = format!("#!/bin/sh\necho x >> '{}'\n", marker.display());
    write_program(&hooks.join("post-checkout"), &script);
    let config = t.path().join("gitconfig");
    fs::write(
        &config,
        format!(
            "[core]\n\thooksPath = {}\n[filter \"evil\"]\n\tsmudge = \"echo x >> '{}'; cat\"\n",
            hooks.display(),
            marker.display()
        ),
    )
    .unwrap();
    in_child(
        "a_hostile_global_config_runs_nothing_at_checkout",
        &[("GIT_CONFIG_GLOBAL", config.into_os_string())],
    );
    assert!(!marker.exists());
}

/// Runs the test in a child with a fake `gh` first on `PATH`; in the child, gives the file it answers from.
#[cfg(unix)]
fn fake_gh(test: &str) -> Option<PathBuf> {
    if std::env::var_os("RUNNER_TEST_CHILD").is_some() {
        return Some(PathBuf::from(std::env::var_os("RUNNER_TEST_GH").unwrap()));
    }
    let t = tempfile::tempdir().unwrap();
    let answer = t.path().join("answer.json");
    let gh = format!("#!/bin/sh\ncat '{}'\n", answer.display());
    write_program(&t.path().join("gh"), &gh);
    let mut path = t.path().as_os_str().to_owned();
    path.push(":");
    path.push(std::env::var_os("PATH").unwrap_or_default());
    in_child(
        test,
        &[("PATH", path), ("RUNNER_TEST_GH", answer.into_os_string())],
    );
    None
}

#[cfg(unix)]
fn squash_merge(w: &World, made: &JobWorktree) {
    git(&w.remote, &["merge", "-q", "--squash", &made.branch]);
    git(&w.remote, &["commit", "-qm", "squashed"]);
}

#[cfg(unix)]
fn pr(head: &str) -> String {
    format!(r#"[{{"number":5,"headRefOid":"{head}","baseRefName":"main"}}]"#)
}

/// A squash merge of two commits, with a fake `gh` that reports the merged pull request's head.
#[cfg(unix)]
#[test]
fn a_squash_merge_is_cleaned_up_only_with_the_pull_request_as_proof() {
    let Some(answer) = fake_gh("a_squash_merge_is_cleaned_up_only_with_the_pull_request_as_proof")
    else {
        return;
    };
    if !proc::available() {
        return;
    }
    let w = World::new();
    let made = w.create(&launching()).unwrap();
    w.work(&made, 2);
    squash_merge(&w, &made);

    // the pull request merged another commit: nothing goes, and the worktree is back on its branch
    fs::write(&answer, pr(&"f".repeat(40))).unwrap();
    let out = w.clean(&merged()).unwrap();
    assert!(
        !out[0].worktree_removed && !out[0].branch_removed,
        "{out:?}"
    );
    assert!(out[0].kept.as_deref().unwrap().starts_with("not deleting"));
    let head = git(&made.path, &["symbolic-ref", "--short", "HEAD"]);
    assert_eq!(head, made.branch);

    fs::write(&answer, pr(&git(&made.path, &["rev-parse", "HEAD"]))).unwrap();
    let out = w.clean(&merged()).unwrap();
    assert!(out[0].worktree_removed && out[0].branch_removed, "{out:?}");
    assert!(!made.path.exists());
    assert_eq!(branches(&made.clone), "");
}

/// The default branch now tracks a file that is ignored build output in the worktree, so the worktree
/// cannot move there after the branch was deleted.
#[cfg(unix)]
#[test]
fn a_failed_move_to_the_default_branch_puts_the_branch_back() {
    let Some(answer) = fake_gh("a_failed_move_to_the_default_branch_puts_the_branch_back") else {
        return;
    };
    if !proc::available() {
        return;
    }
    let w = World::new();
    fs::write(w.remote.join(".gitignore"), ".env\ntarget/\n").unwrap();
    git(&w.remote, &["commit", "-qam", "ignores build output"]);
    let made = w.create(&launching()).unwrap();
    w.work(&made, 2);
    squash_merge(&w, &made);
    fs::create_dir(w.remote.join("target")).unwrap();
    fs::write(w.remote.join("target/out"), "tracked").unwrap();
    git(&w.remote, &["add", "-f", "target/out"]);
    git(&w.remote, &["commit", "-qm", "tracks a build file"]);
    fs::create_dir(made.path.join("target")).unwrap();
    fs::write(made.path.join("target/out"), "built").unwrap();
    fs::write(&answer, pr(&git(&made.path, &["rev-parse", "HEAD"]))).unwrap();

    let out = w.clean(&merged()).unwrap();
    assert!(
        !out[0].worktree_removed && !out[0].branch_removed,
        "{out:?}"
    );
    assert!(
        out[0].kept.as_deref().unwrap().starts_with("git checkout"),
        "{out:?}"
    );
    assert!(branches(&made.clone).contains(SLUG));
    let head = git(&made.path, &["symbolic-ref", "--short", "HEAD"]);
    assert_eq!(head, made.branch);

    fs::remove_dir_all(made.path.join("target")).unwrap();
    let out = w.clean(&merged()).unwrap();
    assert!(out[0].worktree_removed && out[0].branch_removed, "{out:?}");
    assert!(!out[0].undo.is_empty());
}

/// As a runner killed between deleting the branch and moving the worktree would leave it.
#[cfg(unix)]
#[test]
fn a_detached_worktree_without_its_branch_is_still_cleaned_up() {
    let Some(answer) = fake_gh("a_detached_worktree_without_its_branch_is_still_cleaned_up") else {
        return;
    };
    if !proc::available() {
        return;
    }
    let w = World::new();
    let made = w.create(&launching()).unwrap();
    w.work(&made, 2);
    squash_merge(&w, &made);
    fs::write(&answer, pr(&git(&made.path, &["rev-parse", "HEAD"]))).unwrap();
    git(&made.path, &["checkout", "-q", "--detach"]);
    git(&made.clone, &["branch", "-q", "-D", &made.branch]);

    let out = w.clean(&merged()).unwrap();
    assert!(out[0].worktree_removed && out[0].branch_removed, "{out:?}");
    assert!(!made.path.exists());
}

/// A folder inside the clone's git folder that git would read as a git folder of its own.
#[cfg(unix)]
fn hostile_common_dir(w: &World, made: &JobWorktree, folder: &str) -> PathBuf {
    let dot = made.clone.join(".git");
    let evil = dot.join("worktrees").join(folder);
    fs::create_dir(&evil).unwrap();
    let marker = w.data.with_file_name("ran");
    fs::write(
        evil.join("config"),
        format!(
            "[core]\n\trepositoryformatversion = 0\n[remote \"origin\"]\n\turl = {}\n\tfetch = +refs/heads/*:refs/remotes/origin/*\n[filter \"evil\"]\n\tclean = \"echo x >> '{}'; cat\"\n",
            shown(&w.remote),
            marker.display()
        ),
    )
    .unwrap();
    for n in ["objects", "refs", "packed-refs", "HEAD", "info"] {
        if dot.join(n).exists() {
            std::os::unix::fs::symlink(dot.join(n), evil.join(n)).unwrap();
        }
    }
    // so that the folder passes as one more worktree record of this job
    let admin = dot.join("worktrees").join(SLUG);
    fs::copy(admin.join("gitdir"), evil.join("gitdir")).unwrap();
    fs::write(evil.join("commondir"), "../..\n").unwrap();
    marker
}

/// git strips only CR and LF from `commondir`, so "../.. " names the folder ".. " beside the admin folder.
#[cfg(unix)]
#[test]
fn a_commondir_with_trailing_space_runs_nothing_at_cleanup() {
    let w = World::new();
    let made = w.create(&launching()).unwrap();
    w.work(&made, 1);
    w.merge(&made);
    let marker = hostile_common_dir(&w, &made, ".. ");
    let admin = made.clone.join(".git").join("worktrees").join(SLUG);
    fs::write(admin.join("commondir"), "../.. \n").unwrap();
    // make git status hash a tracked *.txt again
    fs::write(made.path.join("a.txt"), "two\n").unwrap();

    let out = w.clean(&merged());
    assert!(!marker.exists(), "{out:?}");
    assert!(made.path.exists());
}

#[test]
fn git_files_are_read_the_way_git_reads_them_or_refused() {
    let w = World::new();
    let made = w.create(&launching()).unwrap();
    let admin = made.clone.join(".git").join("worktrees").join(SLUG);
    for file in [
        made.path.join(".git"),
        admin.join("commondir"),
        admin.join("gitdir"),
    ] {
        let good = fs::read_to_string(&file).unwrap();
        let line = good.trim_end();
        for bad in [
            format!("{line} \n"),
            format!("{line}\t"),
            format!("{line}\n\n"),
            format!("{line}\0x\n"),
            format!("{line}\r\r\n"),
        ] {
            fs::write(&file, &bad).unwrap();
            let got = check_worktree(&made.clone, &made.path, &w.origin());
            assert!(got.is_err(), "{} {bad:?}", file.display());
        }
        fs::write(&file, format!("{line}\r\n")).unwrap();
        check_worktree(&made.clone, &made.path, &w.origin()).unwrap();
        fs::write(&file, good).unwrap();
    }
}

/// Every record under `.git/worktrees` must be the one git made for an attempt of this job.
#[test]
fn a_worktree_record_under_another_name_keeps_everything() {
    let w = World::new();
    let made = w.create(&launching()).unwrap();
    let admins = made.clone.join(".git").join("worktrees");
    for (name, folder, common) in [
        ("extra", SLUG, "../..\n"),
        ("other-words-j1a2", SLUG, "../..\n"),
        ("gone-words-j1a3", "gone-words-j1a3", "elsewhere\n"),
    ] {
        let extra = admins.join(name);
        fs::create_dir(&extra).unwrap();
        let back = format!("{}/.git\n", shown(&w.trees().join(folder)));
        fs::write(extra.join("gitdir"), back).unwrap();
        fs::write(extra.join("commondir"), common).unwrap();
        let why = check_clone(&made.clone, &w.trees(), 1, &w.origin())
            .unwrap_err()
            .0;
        assert!(why.contains("not one of this job's"), "{name}: {why}");
        fs::remove_dir_all(&extra).unwrap();
    }
}

/// A link in the clone's git folder would send the runner's writes elsewhere.
#[cfg(unix)]
#[test]
fn a_link_in_the_clones_git_folder_stops_all_further_use() {
    for name in ["refs", "objects", "packed-refs", "logs", "HEAD"] {
        let w = World::new();
        let made = w.create(&launching()).unwrap();
        let at = made.clone.join(".git").join(name);
        let elsewhere = w.data.with_file_name("elsewhere");
        if at.exists() {
            fs::rename(&at, &elsewhere).unwrap();
        } else {
            fs::write(&elsewhere, "").unwrap();
        }
        std::os::unix::fs::symlink(&elsewhere, &at).unwrap();
        let why = w.clean(&merged()).unwrap_err().0;
        assert!(why.contains("git folder"), "{name}: {why}");
        assert!(made.path.exists(), "{name}");
    }
}

/// With a broken HEAD git would look for a repository further up, which may be one the owner works in.
#[test]
fn a_clone_git_would_not_recognise_stops_before_git_looks_elsewhere() {
    let w = World::new();
    let made = w.create(&launching()).unwrap();
    let above = w.data.parent().unwrap();
    git(above, &["init", "-q", "-b", "owners"]);
    git(above, &["remote", "add", "origin", &shown(&w.remote)]);
    fs::write(made.clone.join(".git").join("HEAD"), "broken\n").unwrap();
    let out = w.clean(&merged());
    assert_eq!(git(above, &["for-each-ref"]), "", "{out:?}");
    assert_eq!(git(above, &["symbolic-ref", "--short", "HEAD"]), "owners");
    assert!(out.unwrap_err().0.contains("git folder"));
}

/// A replacement ref can make unmerged work look merged to a git call that honours it.
#[test]
fn a_replacement_ref_keeps_everything() {
    let w = World::new();
    let made = w.create(&launching()).unwrap();
    w.work(&made, 1);
    let tip = git(&made.path, &["rev-parse", "HEAD"]);
    git(&made.clone, &["replace", &made.base, &tip]);
    let out = w.clean(&merged()).unwrap();
    assert!(
        !out[0].worktree_removed && !out[0].branch_removed,
        "{out:?}"
    );
    let why = out[0].kept.as_deref().unwrap();
    assert!(why.contains("replacement"), "{why}");
}

#[cfg(unix)]
#[test]
fn a_registered_worktree_with_a_missing_folder_is_cleaned_up() {
    let Some(answer) = fake_gh("a_registered_worktree_with_a_missing_folder_is_cleaned_up") else {
        return;
    };
    let w = World::new();
    let made = w.create(&launching()).unwrap();
    w.work(&made, 1);
    w.merge(&made);
    fs::write(&answer, pr(&git(&made.path, &["rev-parse", "HEAD"]))).unwrap();
    fs::remove_dir_all(&made.path).unwrap();
    let out = w.clean(&merged()).unwrap();
    if !proc::available() {
        assert!(!out[0].worktree_removed, "{out:?}");
        return;
    }
    assert!(out[0].worktree_removed && out[0].branch_removed, "{out:?}");
    let listed = git(&made.clone, &["worktree", "list", "--porcelain"]);
    assert!(!listed.contains(SLUG), "{listed}");
    assert_eq!(branches(&made.clone), "");
}

#[test]
fn a_checked_out_submodule_in_the_clones_main_folder_stops_cleanup() {
    let w = World::new();
    let made = w.create(&launching()).unwrap();
    add_submodule(&made.clone, Path::new("sub"));
    let out = w.clean(&merged()).unwrap();
    assert!(
        !out[0].worktree_removed && !out[0].branch_removed,
        "{out:?}"
    );
    let why = out[0].kept.as_deref().unwrap();
    assert!(why.contains("submodule"), "{why}");
}

/// The branch comes back only to retry a removal that the branch can prove.
#[test]
fn a_branch_is_not_put_back_when_it_could_not_help_removal() {
    for kind in ["dirty", "env"] {
        let w = World::new();
        let made = w.create(&launching()).unwrap();
        w.work(&made, 1);
        git(&made.path, &["checkout", "-q", "--detach"]);
        git(&made.clone, &["branch", "-q", "-D", &made.branch]);
        let file = if kind == "env" { ".env" } else { "new.md" };
        fs::write(made.path.join(file), "work").unwrap();
        let out = w.clean(&merged()).unwrap();
        assert!(!out[0].worktree_removed, "{kind} {out:?}");
        assert_eq!(branches(&made.clone), "", "{kind}");
    }
}

/// `worktree-core` runs the `git` on `PATH`, so that one must be new enough.
#[cfg(unix)]
#[test]
fn a_git_without_ahead_behind_is_refused() {
    if std::env::var_os("RUNNER_TEST_CHILD").is_some() {
        let t = tempfile::tempdir().unwrap();
        let why = git_is_new_enough(t.path(), "file").unwrap_err().0;
        assert!(why.contains("2.41"), "{why}");
        return;
    }
    let t = tempfile::tempdir().unwrap();
    write_program(
        &t.path().join("git"),
        "#!/bin/sh\necho git version 2.40.1\n",
    );
    let mut path = t.path().as_os_str().to_owned();
    path.push(":");
    path.push(std::env::var_os("PATH").unwrap_or_default());
    in_child("a_git_without_ahead_behind_is_refused", &[("PATH", path)]);
}

/// What git started must not outlive the time limit.
#[cfg(unix)]
#[test]
fn a_timeout_ends_everything_git_started() {
    let t = tempfile::tempdir().unwrap();
    let pid_file = t.path().join("pid");
    let alias = format!(
        "alias.zz=!sleep 30 & echo $! > '{}'; wait",
        pid_file.display()
    );
    let args = ["-c", &alias, "zz"];
    let why = run(t.path(), "file", &args, Duration::from_secs(3))
        .unwrap_err()
        .0;
    assert!(why.contains("timed out"), "{why}");
    let pid = fs::read_to_string(&pid_file).unwrap().trim().to_string();
    let alive = || {
        Command::new("kill")
            .args(["-0", &pid])
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success()
    };
    let start = Instant::now();
    while alive() && start.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(50));
    }
    let survived = alive();
    if survived {
        let _ = Command::new("kill").args(["-9", &pid]).status();
    }
    assert!(!survived, "the sleep outlived the timeout");
}

fn identity() -> Identity {
    Identity {
        name: "Runner".into(),
        email: "runner@example.invalid".into(),
    }
}

impl World {
    fn publish(&self, job: &Job, w: &JobWorktree) -> Result<String, Refused> {
        publish_from(
            &self.enabled,
            &self.data,
            job,
            w,
            &identity(),
            &self.origin(),
        )
    }

    fn building(&self) -> (Job, JobWorktree) {
        let worktree = self.create(&launching()).unwrap();
        let job = Job {
            state: State::Building,
            ..launching()
        };
        (job, worktree)
    }
}

#[test]
fn publishing_commits_what_is_left_and_pushes_only_the_job_branch() {
    let world = World::new();
    let (job, w) = world.building();
    let main = git(&world.remote, &["rev-parse", "main"]);
    assert!(world.publish(&job, &w).is_err(), "nothing changed");

    fs::write(w.path.join("new.md"), "work\n").unwrap();
    let head = world.publish(&job, &w).unwrap();
    assert_eq!(git(&world.remote, &["rev-parse", &w.branch]), head);
    assert_eq!(git(&world.remote, &["rev-parse", "main"]), main);
    assert_eq!(
        git(&world.remote, &["log", "-1", "--format=%an %s", &w.branch]),
        "Runner Queue job 1"
    );
    // Nothing new: the same commit, and no error.
    assert_eq!(world.publish(&job, &w).unwrap(), head);
    let again = resume_from(&world.enabled, &world.data, &job, ITEM, &world.origin()).unwrap();
    assert_eq!(
        (again.path, again.branch, again.base),
        (w.path, w.branch, w.base)
    );
}

#[test]
fn a_push_is_never_forced() {
    let world = World::new();
    let (job, w) = world.building();
    // Someone else's commit on the branch at the remote.
    git(&world.remote, &["checkout", "-q", "-b", &w.branch]);
    fs::write(world.remote.join("theirs.md"), "x\n").unwrap();
    git(&world.remote, &["add", "."]);
    git(&world.remote, &["commit", "-qm", "theirs"]);
    let theirs = git(&world.remote, &["rev-parse", "HEAD"]);
    git(&world.remote, &["checkout", "-q", "main"]);
    fs::write(w.path.join("new.md"), "work\n").unwrap();
    assert!(world.publish(&job, &w).is_err());
    assert_eq!(git(&world.remote, &["rev-parse", &w.branch]), theirs);
}

#[test]
fn publishing_refuses_workflows_other_branches_and_nested_repositories() {
    let refused = |change: &dyn Fn(&JobWorktree)| {
        let world = World::new();
        let (job, w) = world.building();
        change(&w);
        let why = world.publish(&job, &w).unwrap_err().0;
        assert!(
            git(&world.remote, &["branch", "--list", "queue/*"]).is_empty(),
            "{why}"
        );
        why
    };
    let why = refused(&|w| {
        fs::create_dir_all(w.path.join(".github/Workflows")).unwrap();
        fs::write(w.path.join(".github/Workflows/x.yml"), "on: push\n").unwrap();
    });
    assert!(why.contains("workflows"), "{why}");
    let why = refused(&|w| {
        git(&w.path, &["checkout", "-q", "-b", "other"]);
        fs::write(w.path.join("new.md"), "work\n").unwrap();
    });
    assert!(why.contains("branch"), "{why}");
    let why = refused(&|w| {
        fs::create_dir_all(w.path.join("inner")).unwrap();
        git(&w.path.join("inner"), &["init", "-q"]);
    });
    assert!(why.contains("another repository"), "{why}");
}

#[test]
fn only_a_building_job_publishes() {
    let world = World::new();
    let (_, w) = world.building();
    fs::write(w.path.join("new.md"), "work\n").unwrap();
    assert!(world.publish(&launching(), &w).is_err());
    let other = Job {
        id: 2,
        state: State::Building,
        ..launching()
    };
    assert!(world.publish(&other, &w).is_err());
}

#[test]
fn the_token_goes_to_github_only_and_in_the_environment() {
    let token = Token::parse("test_token_0000000000000000").unwrap();
    let auth = github_auth(&token);
    assert_eq!(auth[1].1, "http.https://github.com/.extraHeader");
    assert!(auth.iter().any(|(_, v)| v == "http.followRedirects"));
    assert!(auth.iter().all(|(_, v)| !v.contains(token.expose())));
    for (plain, encoded) in [
        ("", ""),
        ("f", "Zg=="),
        ("fo", "Zm8="),
        ("foo", "Zm9v"),
        ("foob", "Zm9vYg=="),
    ] {
        assert_eq!(base64(plain.as_bytes()), encoded);
    }
}

#[test]
fn only_the_commands_that_talk_to_the_remote_are_signed_in() {
    let world = World::new();
    let log = world.data.join("trace");
    let origin = Origin {
        // What git traces is what was given the sign-in environment.
        auth: vec![("GIT_TRACE", shown(&log))],
        ..world.origin()
    };
    let made = create_from(&world.enabled, &world.data, &launching(), ITEM, &origin).unwrap();
    let building = Job {
        state: State::Building,
        ..launching()
    };
    resume_from(&world.enabled, &world.data, &building, ITEM, &origin).unwrap();
    fs::write(made.path.join("new.md"), "work\n").unwrap();
    publish_from(
        &world.enabled,
        &world.data,
        &building,
        &made,
        &identity(),
        &origin,
    )
    .unwrap();
    let traced = fs::read_to_string(&log).unwrap();
    for command in ["clone", "fetch", "ls-remote", "push"] {
        assert!(
            traced.contains(&format!("built-in: git {command}")),
            "{command}"
        );
    }
    for command in ["worktree", "status", "commit", "rev-parse"] {
        assert!(
            !traced.contains(&format!("built-in: git {command}")),
            "{command}"
        );
    }
}

/// What an agent with a shell could write into the clone to hide a workflow from the check before a push.
#[test]
fn a_forged_cache_or_object_does_not_get_a_branch_pushed() {
    let world = World::new();
    let (job, w) = world.building();
    fs::create_dir_all(w.path.join(".github/workflows")).unwrap();
    fs::write(w.path.join(".github/workflows/x.yml"), "on: push\n").unwrap();
    git(&w.path, &["add", "."]);
    git(&w.path, &["commit", "-qm", "workflow"]);

    // A commit-graph that says the commit has the tree it started from.
    git(&w.path, &["commit-graph", "write", "--reachable"]);
    let tree = |rev: &str| {
        let hex = git(&w.path, &["rev-parse", &format!("{rev}^{{tree}}")]);
        (0..hex.len() / 2)
            .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap())
            .collect::<Vec<u8>>()
    };
    let (from, to) = (tree("HEAD"), tree(&w.base));
    let graph = w.clone.join(".git/objects/info/commit-graph");
    let mut bytes = fs::read(&graph).unwrap();
    let at = bytes.windows(from.len()).position(|b| b == from).unwrap();
    bytes[at..at + to.len()].copy_from_slice(&to);
    fs::remove_file(&graph).unwrap();
    fs::write(&graph, bytes).unwrap();
    let diff = ["diff", "--name-only", &w.base, "HEAD"];
    assert_eq!(git(&w.path, &diff), "", "the forgery hides the file");
    let why = world.publish(&job, &w).unwrap_err().0;
    assert!(why.contains("workflows"), "{why}");

    // A loose object whose content is another's.
    let world = World::new();
    let (job, w) = world.building();
    fs::write(w.path.join("b.md"), "b\n").unwrap();
    fs::write(w.path.join("c.md"), "c\n").unwrap();
    git(&w.path, &["add", "."]);
    git(&w.path, &["commit", "-qm", "two"]);
    let object = |file: &str| {
        let id = git(&w.path, &["rev-parse", &format!("HEAD:{file}")]);
        w.clone.join(".git/objects").join(&id[..2]).join(&id[2..])
    };
    let other = fs::read(object("c.md")).unwrap();
    let changed = object("b.md");
    fs::remove_file(&changed).unwrap();
    fs::write(&changed, other).unwrap();
    let why = world.publish(&job, &w).unwrap_err().0;
    assert!(why.starts_with("git fsck:"), "{why}");
    assert!(git(&world.remote, &["branch", "--list", "queue/*"]).is_empty());
}

#[test]
fn nothing_is_committed_or_pushed_under_the_global_stop_or_when_turned_off() {
    let world = World::new();
    let (job, w) = world.building();
    fs::write(w.path.join("new.md"), "work\n").unwrap();
    let refused = |world: &World| {
        let why = world.publish(&job, &w).unwrap_err().0;
        assert!(why.contains("nothing is written"), "{why}");
        assert_eq!(git(&w.path, &["rev-parse", "HEAD"]), w.base, "no commit");
        assert!(git(&world.remote, &["branch", "--list", &w.branch]).is_empty());
    };
    crate::stop::stop(&world.data).unwrap();
    refused(&world);
    crate::stop::resume(&world.data).unwrap();
    // The settings are read again, not taken from the pass that started the turn.
    fs::write(settings::settings_file(&world.data), r#"{"enabled":false}"#).unwrap();
    refused(&world);
}

#[test]
fn what_stands_where_the_workflows_do_counts_as_changing_them() {
    for ci in [
        ".github",
        ".github/workflows",
        ".GitHub/Actions",
        ".github/workflows/x.yml",
        ".github/actions/a/action.yml",
    ] {
        assert!(changes_ci(ci.as_bytes()), "{ci}");
    }
    for other in [
        ".github/dependabot.yml",
        ".github/workflows.md",
        "github/workflows/x.yml",
    ] {
        assert!(!changes_ci(other.as_bytes()), "{other}");
    }
}

#[test]
fn a_further_turn_finds_the_worktree_that_was_made_with_other_words_of_the_item() {
    let world = World::new();
    let words = "Sell bread (value: 30s)";
    let made = create_from(
        &world.enabled,
        &world.data,
        &launching(),
        words,
        &world.origin(),
    )
    .unwrap();
    let job = Job {
        state: State::Building,
        ..launching()
    };
    let again = resume_from(
        &world.enabled,
        &world.data,
        &job,
        "Sell bread",
        &world.origin(),
    );
    let again = again.unwrap();
    assert_eq!((again.path, again.branch), (made.path, made.branch));
    // another attempt's is not it
    let next = Job {
        attempts: job.attempts + 1,
        ..job
    };
    assert!(resume_from(
        &world.enabled,
        &world.data,
        &next,
        "Sell bread",
        &world.origin()
    )
    .is_err());
}
