//! Temporary real git repositories stand in for GitHub. Nothing here touches the network or a real `gh`.

use super::*;
use crate::settings;

const REPO: &str = "owner/name";
const ITEM: &str = "**C3** Add the job worktrees: café, `rm -rf $(x)` and ../../etc";
const SLUG: &str = "add-the-job-worktrees-and-etc-j1a1";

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
        }
    }

    fn create(&self, job: &Job) -> Result<JobWorktree, Refused> {
        create_from(&self.enabled, &self.data, job, ITEM, &self.origin())
    }

    fn clean(&self, job: &Job) -> Result<Vec<Cleaned>, Refused> {
        clean_up_from(&self.enabled, &self.data, job, &self.origin())
    }

    fn clones(&self) -> PathBuf {
        self.data.join("runner-clones").join("owner")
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
    assert_eq!(slug(ITEM).as_deref(), Some("add-the-job-worktrees-and-etc"));
    assert_eq!(slug("Fix it"), None, "one usable word");
    assert_eq!(slug("añadir más"), None);
    assert_eq!(slug("--upload-pack=x; y"), Some("upload-pack".into()));
    let long = slug(&format!("{} tail words here", "x".repeat(200))).unwrap();
    assert_eq!(long, "tail-words-here");
    assert!(slug(&"abcdefghij ".repeat(50)).unwrap().len() <= MAX_SLUG);
    assert!(is_of_job(SLUG, 1));
    for other in ["x-j11a1", "x-j1a", "j1a1", "x-j1a1b", "X-j1a1", "x/y-j1a1"] {
        assert!(!is_of_job(other, 1), "{other}");
    }
}

#[test]
fn the_clone_comes_from_github_over_https_only() {
    let o = Origin::github(REPO);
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
    assert_eq!(first.clone, w.clones().join("name"));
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
    open_clone(&w.clones(), "name").unwrap();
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
    assert!(create_from(&w.enabled, &w.data, &launching(), "one", &origin).is_err());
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
    git(&w.clones().join("name"), &["branch", &branch, "HEAD"]);
    let why = w.create(&launching()).unwrap_err().0;
    assert!(why.contains("already exists"), "{why}");
    assert!(!taken.exists());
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
            _ => fs::remove_file(w.clones().join("name~seal")).unwrap(),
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

/// Where running programs cannot be listed, `worktree-core` wants a person's acknowledgement, which the
/// runner never gives.
#[test]
fn a_merged_job_is_cleaned_up_through_worktree_core() {
    let w = World::new();
    let made = w.create(&launching()).unwrap();
    w.work(&made, 2);
    w.merge(&made);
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

/// A squash merge of two commits, with a fake `gh` that reports the merged pull request's head.
#[cfg(unix)]
#[test]
fn a_squash_merge_is_cleaned_up_only_with_the_pull_request_as_proof() {
    if std::env::var_os("RUNNER_TEST_CHILD").is_none() {
        let t = tempfile::tempdir().unwrap();
        let answer = t.path().join("answer.json");
        let gh = format!("#!/bin/sh\ncat '{}'\n", answer.display());
        write_program(&t.path().join("gh"), &gh);
        let mut path = t.path().as_os_str().to_owned();
        path.push(":");
        path.push(std::env::var_os("PATH").unwrap_or_default());
        return in_child(
            "a_squash_merge_is_cleaned_up_only_with_the_pull_request_as_proof",
            &[("PATH", path), ("RUNNER_TEST_GH", answer.into_os_string())],
        );
    }
    if !proc::available() {
        return;
    }
    let answer = PathBuf::from(std::env::var_os("RUNNER_TEST_GH").unwrap());
    let w = World::new();
    let made = w.create(&launching()).unwrap();
    w.work(&made, 2);
    git(&w.remote, &["merge", "-q", "--squash", &made.branch]);
    git(&w.remote, &["commit", "-qm", "squashed"]);
    let pr = |head: &str| format!(r#"[{{"number":5,"headRefOid":"{head}","baseRefName":"main"}}]"#);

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
