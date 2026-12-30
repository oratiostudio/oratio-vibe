use super::*;
use std::net::TcpListener;

const UNKNOWN_EXTENSION: &str = "This repository uses a git extension that the app does not know, so it is not fetched. Use git fetch in a terminal.";
const ASKS: &[u8] = b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"x\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

/// A project, the repository it was cloned from, and a data folder.
struct Fix {
    dir: tempfile::TempDir,
}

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
    String::from_utf8(out.stdout).unwrap()
}

impl Fix {
    /// The remote has a commit on main, a new branch and a new tag that the project does not have. The project has uncommitted work.
    fn new() -> Fix {
        let f = Fix {
            dir: tempfile::tempdir().unwrap(),
        };
        std::fs::create_dir_all(f.remote()).unwrap();
        sh(&f.remote(), &["init", "-q", "-b", "main"]);
        std::fs::write(f.remote().join("a.txt"), "one\n").unwrap();
        sh(&f.remote(), &["add", "."]);
        sh(&f.remote(), &["commit", "-q", "-m", "first"]);
        std::fs::create_dir(f.dir.path().join("scan")).unwrap();
        let to = f.project();
        sh(
            f.dir.path(),
            &[
                "clone",
                "-q",
                &f.remote().to_string_lossy(),
                &to.to_string_lossy(),
            ],
        );
        sh(&to, &["branch", "mine"]);
        std::fs::write(to.join("a.txt"), "staged\n").unwrap();
        sh(&to, &["add", "."]);
        std::fs::write(to.join("a.txt"), "not staged\n").unwrap();
        std::fs::write(f.remote().join("a.txt"), "two\n").unwrap();
        sh(&f.remote(), &["commit", "-q", "-am", "second"]);
        sh(&f.remote(), &["branch", "agent/work"]);
        // names that a refspec of the repository could write over
        sh(&f.remote(), &["branch", "mine"]);
        sh(&f.remote(), &["tag", "v1"]);
        f
    }
    fn remote(&self) -> PathBuf {
        self.dir.path().join("remote")
    }
    fn project(&self) -> PathBuf {
        self.dir.path().join("scan").join("own")
    }
    fn data(&self) -> PathBuf {
        self.dir.path().join("data")
    }
    fn source(&self) -> Source {
        Source {
            url: self.remote().to_string_lossy().into_owned(),
            protocol: "file",
        }
    }
    fn fetch(&self) -> Result<Fetched, String> {
        self.from(&self.source(), NETWORK_TIME)
    }
    fn at(&self, dir: &Path) -> Result<Fetched, String> {
        self.of(dir, &self.source(), NETWORK_TIME)
    }
    fn from(&self, source: &Source, limit: Duration) -> Result<Fetched, String> {
        self.of(&self.project(), source, limit)
    }
    fn of(&self, dir: &Path, source: &Source, limit: Duration) -> Result<Fetched, String> {
        // the lock is for the whole program, and tests run side by side
        loop {
            match fetch(&self.data(), dir, source, limit) {
                Err(e) if e.starts_with("Another fetch") => {
                    std::thread::sleep(Duration::from_millis(20))
                }
                other => return other,
            }
        }
    }
    fn tip(&self) -> String {
        sh(&self.remote(), &["rev-parse", "main"])
    }
    fn tracking(&self, branch: &str) -> String {
        sh(
            &self.project(),
            &["rev-parse", &format!("refs/remotes/origin/{branch}")],
        )
    }
    /// Everything that a fetch must leave alone.
    fn rest(&self) -> Vec<Vec<u8>> {
        let p = self.project();
        let git = p.join(".git");
        vec![
            sh(
                &p,
                &[
                    "for-each-ref",
                    "refs/heads",
                    "refs/tags",
                    "refs/stash",
                    "refs/notes",
                ],
            )
            .into_bytes(),
            std::fs::read(git.join("HEAD")).unwrap(),
            std::fs::read(git.join("index")).unwrap(),
            std::fs::read(git.join("config")).unwrap(),
            std::fs::read(p.join("a.txt")).unwrap(),
            sh(&p, &["symbolic-ref", "refs/remotes/origin/HEAD"]).into_bytes(),
            format!("{:?}", names(&git)).into_bytes(),
            format!("{:?}", names(&p)).into_bytes(),
        ]
    }
}

fn names(dir: &Path) -> Vec<String> {
    let all = std::fs::read_dir(dir).unwrap();
    let mut all: Vec<_> = all
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    all.sort();
    all
}

#[test]
fn only_tracking_refs_and_objects_change() {
    let f = Fix::new();
    let before = f.rest();
    assert_eq!(f.fetch().unwrap(), Fetched { moved: 1, added: 2 });
    assert_eq!(f.rest(), before);
    for branch in ["main", "mine", "agent/work"] {
        assert_eq!(f.tracking(branch), f.tip(), "{branch}");
    }
    sh(&f.project(), &["fsck", "--connectivity-only"]);
    assert_eq!(
        names(&f.data()),
        Vec::<String>::new(),
        "the temporary folder is gone"
    );
    // nothing new
    assert_eq!(f.fetch().unwrap(), Fetched::default());
}

#[test]
fn only_what_is_missing_is_downloaded() {
    let f = Fix::new();
    let count = || -> usize {
        let all = sh(
            &f.project(),
            &["cat-file", "--batch-all-objects", "--batch-check"],
        );
        all.lines().count()
    };
    let (before, packs) = (count(), names(&f.project().join(".git/objects/pack")));
    f.fetch().unwrap();
    // the second commit, its tree and its file
    assert_eq!(count(), before + 3);
    assert_eq!(names(&f.project().join(".git/objects/pack")), packs);
}

/// Every ref that was there still is, whatever is gone on the remote and whatever the configuration asks for.
#[test]
fn no_ref_is_ever_removed() {
    let f = Fix::new();
    for branch in ["queue/add-export-j1a1", "gone/packed"] {
        sh(&f.remote(), &["branch", branch]);
    }
    f.fetch().unwrap();
    sh(&f.project(), &["pack-refs", "--all"]);
    sh(&f.project(), &["config", "fetch.prune", "true"]);
    sh(&f.project(), &["config", "remote.origin.prune", "true"]);
    let refs = || sh(&f.project(), &["for-each-ref"]);
    let before = refs();
    for branch in ["queue/add-export-j1a1", "gone/packed", "agent/work", "mine"] {
        sh(&f.remote(), &["branch", "-D", branch]);
    }
    sh(&f.remote(), &["tag", "-d", "v1"]);
    assert_eq!(f.fetch().unwrap(), Fetched::default());
    assert_eq!(refs(), before);
    // and with something to save as well
    std::fs::write(f.remote().join("a.txt"), "three\n").unwrap();
    sh(&f.remote(), &["commit", "-q", "-am", "third"]);
    assert_eq!(f.fetch().unwrap().moved, 1);
    let name = |l: &str| l.split_whitespace().last().unwrap().to_string();
    let names = |all: &str| all.lines().map(name).collect::<Vec<_>>();
    assert_eq!(names(&refs()), names(&before));
}

#[test]
fn a_worktree_fetches_into_its_repository() {
    let f = Fix::new();
    let wt = f.dir.path().join("scan").join("wt");
    sh(
        &f.project(),
        &["worktree", "add", "-q", &wt.to_string_lossy(), "mine"],
    );
    let before = f.rest();
    assert_eq!(f.at(&wt).unwrap().moved, 1);
    assert_eq!(f.rest(), before);
    assert_eq!(f.tracking("main"), f.tip());
}

/// Every setting known to run a program, change the address or widen what is written, and hooks in both places.
#[cfg(unix)]
#[test]
fn the_repositorys_configuration_runs_nothing_and_redirects_nothing() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fix::new();
    let (p, ran) = (f.project(), f.dir.path().join("ran"));
    let evil = f.dir.path().join("evil");
    std::fs::write(
        &evil,
        format!("#!/bin/sh\necho \"$0 $*\" >> '{}'\nexit 0\n", ran.display()),
    )
    .unwrap();
    std::fs::set_permissions(&evil, std::fs::Permissions::from_mode(0o755)).unwrap();
    let evil = evil.to_string_lossy().into_owned();
    let hooks = f.dir.path().join("hooks");
    std::fs::create_dir(&hooks).unwrap();
    for at in [&hooks, &p.join(".git/hooks")] {
        std::fs::create_dir_all(at).unwrap();
        for hook in [
            "reference-transaction",
            "post-checkout",
            "pre-auto-gc",
            "post-index-change",
        ] {
            std::fs::copy(&evil, at.join(hook)).unwrap();
        }
    }
    let ext = format!("ext::{evil}");
    for (key, value) in [
        ("core.hooksPath", hooks.to_str().unwrap()),
        ("core.sshCommand", &evil),
        ("core.gitProxy", &evil),
        ("core.askPass", &evil),
        ("core.fsmonitor", &evil),
        ("core.pager", &evil),
        ("core.alternateRefsCommand", &evil),
        ("credential.helper", &evil),
        ("gc.recentObjectsHook", &evil),
        ("gc.auto", "1"),
        ("maintenance.auto", "true"),
        ("fetch.recurseSubmodules", "true"),
        ("submodule.recurse", "true"),
        ("fetch.prune", "true"),
        ("fetch.pruneTags", "true"),
        ("protocol.allow", "always"),
        ("protocol.ext.allow", "always"),
        ("remote.origin.url", &ext),
        ("remote.origin.uploadpack", &evil),
        ("remote.origin.tagOpt", "--tags"),
        ("remote.origin.fetch", "+refs/heads/*:refs/heads/*"),
        (
            &format!("url.{ext}.insteadOf"),
            f.remote().to_str().unwrap(),
        ),
    ] {
        sh(&p, &["config", key, value]);
    }
    // the trap works: git itself, asked to fetch here, runs it
    let _ = Command::new("git").arg("-C").arg(&p).arg("fetch").output();
    assert!(ran.exists());
    std::fs::remove_file(&ran).unwrap();

    let before = f.rest();
    // `rest` asks git too, which may run the trap
    let _ = std::fs::remove_file(&ran);
    assert_eq!(f.fetch().unwrap().moved, 1);
    assert!(!ran.exists(), "{}", std::fs::read_to_string(&ran).unwrap());
    assert_eq!(f.rest(), before);
    assert_eq!(f.tracking("main"), f.tip());
}

#[test]
fn hooks_in_the_configuration_partial_and_shallow_clones_are_refused() {
    for (key, says) in [
        ("hook.x.command", "defines hooks"),
        ("Hook.x.event", "defines hooks"),
        ("remote.other.promisor", "partial clone"),
        ("core.sharedRepository", "Several users"),
    ] {
        let f = Fix::new();
        // by an included file too
        let more = f.dir.path().join("more");
        sh(
            &f.project(),
            &["config", "-f", &more.to_string_lossy(), key, "true"],
        );
        sh(
            &f.project(),
            &["config", "include.path", &more.to_string_lossy()],
        );
        let old = f.tracking("main");
        assert!(f.fetch().unwrap_err().contains(says), "{key}");
        assert_eq!(f.tracking("main"), old);
    }
    let f = Fix::new();
    std::fs::write(f.project().join(".git/shallow"), f.tracking("main")).unwrap();
    assert!(f.fetch().unwrap_err().contains("shallow"));
}

#[test]
fn a_tracking_ref_that_points_at_a_branch_does_not_move_the_branch() {
    let f = Fix::new();
    let mine = sh(&f.project(), &["rev-parse", "refs/heads/mine"]);
    sh(
        &f.project(),
        &[
            "symbolic-ref",
            "refs/remotes/origin/main",
            "refs/heads/mine",
        ],
    );
    f.fetch().unwrap();
    assert_eq!(sh(&f.project(), &["rev-parse", "refs/heads/mine"]), mine);
    assert_eq!(f.tracking("main"), f.tip());
}

#[cfg(unix)]
#[test]
fn a_linked_folder_in_the_git_folder_is_refused() {
    for at in [
        "refs/remotes/origin",
        "refs/remotes/origin/agent",
        "objects/zz",
        "reftable",
    ] {
        let f = Fix::new();
        let git = f.project().join(".git");
        let at = git.join(at);
        let _ = std::fs::remove_dir_all(&at);
        let _ = std::fs::remove_file(&at);
        std::os::unix::fs::symlink(git.join("refs/heads"), &at).unwrap();
        let heads = sh(&f.project(), &["for-each-ref", "refs/heads"]);
        assert!(f.fetch().unwrap_err().contains("is a link or"));
        assert_eq!(sh(&f.project(), &["for-each-ref", "refs/heads"]), heads);
    }
}

#[cfg(unix)]
#[test]
fn a_linked_file_of_refs_is_refused() {
    let f = Fix::new();
    let (at, other) = (
        f.project().join(".git/packed-refs"),
        f.dir.path().join("other"),
    );
    std::fs::rename(&at, &other).unwrap();
    std::os::unix::fs::symlink(&other, &at).unwrap();
    assert!(f.fetch().unwrap_err().contains("is a link or"));
}

/// With HEAD on the ref that moves, git writes HEAD's log as well, with the name in the repository's configuration.
#[cfg(unix)]
#[test]
fn the_log_of_head_writes_to_no_other_file() {
    let f = Fix::new();
    let (p, rc) = (f.project(), f.dir.path().join("rc"));
    let head = |to: &str| std::fs::write(p.join(".git/HEAD"), format!("ref: {to}\n")).unwrap();
    std::fs::write(&rc, "mine\n").unwrap();
    sh(&p, &["config", "user.name", "x; touch llama; #"]);
    let log = p.join(".git/logs/HEAD");
    std::fs::remove_file(&log).unwrap();
    std::os::unix::fs::symlink(&rc, &log).unwrap();
    for to in ["refs/remotes/origin/main", "refs/heads/main"] {
        head(to);
        assert!(f.fetch().is_err(), "{to}");
    }
    std::fs::remove_file(&log).unwrap();
    head("refs/remotes/origin/main");
    assert!(f.fetch().unwrap_err().contains("not a branch"));
    assert_eq!(std::fs::read_to_string(&rc).unwrap(), "mine\n");

    // nor does the name reach the log that is written
    head("refs/heads/main");
    f.fetch().unwrap();
    let log = std::fs::read_to_string(p.join(".git/logs/refs/remotes/origin/main")).unwrap();
    assert!(
        log.contains("Oratio Vibe") && !log.contains("llama"),
        "{log}"
    );
}

/// A worktree has a HEAD and a log of its own, which are not touched.
#[cfg(unix)]
#[test]
fn the_head_of_a_worktree_writes_to_no_other_file() {
    let f = Fix::new();
    let (wt, rc) = (
        f.dir.path().join("scan").join("wt"),
        f.dir.path().join("rc"),
    );
    sh(
        &f.project(),
        &["worktree", "add", "-q", &wt.to_string_lossy(), "mine"],
    );
    std::fs::write(&rc, "mine\n").unwrap();
    let own = f.project().join(".git/worktrees/wt");
    std::fs::write(own.join("HEAD"), "ref: refs/remotes/origin/main\n").unwrap();
    let _ = std::fs::remove_file(own.join("logs/HEAD"));
    std::fs::create_dir_all(own.join("logs")).unwrap();
    std::os::unix::fs::symlink(&rc, own.join("logs/HEAD")).unwrap();
    assert_eq!(f.at(&wt).unwrap().moved, 1);
    assert_eq!(std::fs::read_to_string(&rc).unwrap(), "mine\n");
}

/// `.git/commondir` names a folder that names one more. git follows both, and the refs it would write are in the last.
#[test]
fn a_git_folder_that_leads_on_to_another_is_refused() {
    let (f, other) = (Fix::new(), Fix::new());
    let old = other.tracking("main");
    let git = f.project().join(".git");
    let between = f.dir.path().join("between");
    std::fs::create_dir(&between).unwrap();
    for part in ["HEAD", "config"] {
        std::fs::copy(git.join(part), between.join(part)).unwrap();
    }
    for part in ["objects", "refs"] {
        std::fs::create_dir(between.join(part)).unwrap();
    }
    let to = |p: &Path| format!("{}\n", p.display());
    std::fs::write(git.join("commondir"), to(&between)).unwrap();
    std::fs::write(between.join("commondir"), to(&other.project().join(".git"))).unwrap();
    assert!(f.fetch().unwrap_err().contains("points at another one"));
    assert_eq!(other.tracking("main"), old);
}

#[cfg(unix)]
#[test]
fn a_folder_that_cannot_be_listed_is_refused() {
    use std::os::unix::fs::PermissionsExt;
    for at in ["refs/remotes/origin", "logs/refs/remotes/origin", "objects"] {
        let f = Fix::new();
        let at = f.project().join(".git").join(at);
        let mode = |m| std::fs::set_permissions(&at, std::fs::Permissions::from_mode(m)).unwrap();
        mode(0o311);
        // root can list it all the same
        let hidden = std::fs::read_dir(&at).is_err();
        let got = f.fetch();
        mode(0o755);
        assert!(!hidden || got.unwrap_err().contains("is a link or"));
    }
}

#[test]
fn a_list_of_refs_that_names_files_elsewhere_is_refused() {
    let f = Fix::new();
    let folder = f.project().join(".git/reftable");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("tables.list"), "../../x/.git/reftable/a.ref\n").unwrap();
    assert!(f.fetch().unwrap_err().contains("names files elsewhere"));
}

/// The other way to keep refs, where this git has it.
#[test]
fn a_repository_with_reftable_is_fetched() {
    let f = Fix::new();
    let moved = Command::new("git")
        .arg("-C")
        .arg(f.project())
        .args(["refs", "migrate", "--ref-format=reftable"])
        .output()
        .unwrap();
    if !moved.status.success() {
        return;
    }
    assert_eq!(f.fetch().unwrap().moved, 1);
    assert_eq!(f.tracking("main"), f.tip());
}

#[test]
fn orders_leave_out_head_and_expect_the_old_position() {
    let map = |all: &[(&str, &str)]| {
        all.iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    };
    let before = map(&[
        ("refs/remotes/origin/a", "1"),
        ("refs/remotes/origin/b", "1"),
        ("refs/remotes/origin/old", "1"),
        ("refs/remotes/origin/queue/old-j1a1", "1"),
    ]);
    let new = map(&[
        ("refs/new/HEAD", "2"),
        ("refs/new/a", "2"),
        ("refs/new/b", "1"),
        ("refs/new/c", "3"),
    ]);
    let (text, fetched) = orders(&before, &new);
    assert_eq!(
        text,
        "update refs/remotes/origin/a 2 1\ncreate refs/remotes/origin/c 3\n"
    );
    assert_eq!(fetched, Fetched { moved: 1, added: 1 });
}

#[test]
fn the_address_is_always_https_to_github_without_credentials() {
    for origin in [
        "https://someone:s3cret@github.com/o/r.git",
        "git@github.com:o/r.git",
        "ssh://git@ssh.github.com:443/o/r",
        "http://github.com/o/r",
    ] {
        let s = github(origin).unwrap();
        assert_eq!(
            (s.url.as_str(), s.protocol),
            ("https://github.com/o/r.git", "https"),
            "{origin}"
        );
    }
    for origin in [
        "ext::sh -c x",
        "/tmp/r",
        "file:///tmp/r",
        "https://example.com/o/r",
        "--upload-pack=x",
        "",
    ] {
        assert!(github(origin).is_err(), "{origin}");
    }
}

#[test]
fn another_transport_is_refused_and_an_error_shows_no_address() {
    let f = Fix::new();
    let ran = f.dir.path().join("ran");
    let old = f.tracking("main");
    for url in [
        format!("ext::touch {}", ran.display()),
        f.remote().to_string_lossy().into_owned(),
        "https://someone:s3cret@127.0.0.1:1/o/r.git".into(),
    ] {
        let e = f
            .from(
                &Source {
                    url,
                    protocol: "https",
                },
                NETWORK_TIME,
            )
            .unwrap_err();
        assert!(
            !e.contains("s3cret") && !e.contains("127.0.0.1") && !e.contains("remote"),
            "{e}"
        );
    }
    assert!(!ran.exists());
    assert_eq!(f.tracking("main"), old);
}

#[test]
fn a_server_that_does_not_answer_is_given_up_and_one_that_asks_for_a_sign_in_gets_no_prompt() {
    let f = Fix::new();
    let old = f.tracking("main");
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = |l: &TcpListener| Source {
        url: format!("http://{}/o/r.git", l.local_addr().unwrap()),
        protocol: "http",
    };
    let e = f.from(&at(&silent), Duration::from_secs(1)).unwrap_err();
    assert!(e.contains("too long"), "{e}");

    let asks = TcpListener::bind("127.0.0.1:0").unwrap();
    let from = at(&asks);
    std::thread::spawn(move || {
        for s in asks.incoming() {
            let mut s = s.unwrap();
            let _ = s.read(&mut [0; 4096]);
            let _ = s.write_all(ASKS);
        }
    });
    let e = f.from(&from, Duration::from_secs(30)).unwrap_err();
    assert!(e.contains("did not let"), "{e}");
    assert_eq!(f.tracking("main"), old);
    assert_eq!(names(&f.data()), Vec::<String>::new());
}

#[test]
fn only_a_project_of_the_saved_scan_is_fetched() {
    let f = Fix::new();
    let run = |p: &Path| run(&f.data(), &p.to_string_lossy()).unwrap_err();
    assert!(run(&f.project()).contains("not saved"));
    std::fs::create_dir_all(f.data()).unwrap();
    let root = f.dir.path().join("scan").to_string_lossy().into_owned();
    let saved = settings::Settings {
        root,
        use_gh: false,
    };
    settings::write(&f.data(), &saved).unwrap();
    assert!(run(&f.remote()).contains("not one the current scan found"));
    // found, and stopped at the address, which is a folder here
    assert!(run(&f.project()).contains("github.com"));
}

/// Only the button's command may start one: no watcher, scan, command line or MCP server.
#[test]
fn nothing_but_the_click_reaches_it() {
    let lib = include_str!("lib.rs");
    let code = &lib[..lib.find("mod tests {").unwrap()];
    assert_eq!(code.matches("fetch::run(").count(), 1);
    assert_eq!(
        code.matches("fetch_cmd").count(),
        2,
        "its definition and its registration"
    );
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut folders = vec![root.join("src"), root.join("../crates")];
    let mut read = 0;
    while let Some(folder) = folders.pop() {
        for e in std::fs::read_dir(folder).unwrap() {
            let path = e.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            if path.is_dir() {
                folders.push(path);
            } else if name.ends_with(".rs")
                && !["lib.rs", "fetch.rs", "fetch_tests.rs"].contains(&name.as_str())
            {
                let text = std::fs::read_to_string(&path).unwrap();
                assert!(
                    !text.contains("fetch::run") && !text.contains("fetch_cmd"),
                    "{}",
                    path.display()
                );
                read += 1;
            }
        }
    }
    assert!(read > 50);
}

/// By hand, over the network: `cargo test -p project-explorer -- --ignored a_real`. A small public repository.
#[test]
#[ignore = "uses the network"]
fn a_real_repository_on_github_is_fetched() {
    let f = Fix::new();
    let from = |repo: &str| github(&format!("https://github.com/{repo}")).unwrap();
    let e = f.from(&from("octocat/no-such-repository-here"), NETWORK_TIME);
    assert!(e.unwrap_err().contains("did not let"));
    let got = f.from(&from("octocat/Hello-World"), NETWORK_TIME).unwrap();
    assert!(got.added >= 1 && !f.tracking("master").is_empty());
}

/// Two repositories: the refs of the one that is fetched are said to be those of the other.
#[test]
fn refs_kept_in_another_repository_are_refused() {
    let (f, other) = (Fix::new(), Fix::new());
    let old = other.tracking("main");
    let at = other.project().join(".git");
    for value in [
        format!("files://{}", at.display()),
        "reftable:///x".to_string(),
        "FILES://x".to_string(),
    ] {
        // written by hand: git may refuse to work here once it is set
        let config = f.project().join(".git/config");
        let was = std::fs::read_to_string(&config).unwrap();
        let more = format!(
            "[core]\n\trepositoryformatversion = 1\n[extensions]\n\trefStorage = {value}\n"
        );
        std::fs::write(&config, format!("{was}{more}")).unwrap();
        let e = f.fetch().unwrap_err();
        // a git from before addresses does not read such a repository at all
        assert!(
            e == UNKNOWN_EXTENSION || e.contains("could not be read"),
            "{e}"
        );
        std::fs::write(&config, was).unwrap();
    }
    assert_eq!(other.tracking("main"), old);
    sh(
        &f.project(),
        &["config", "extensions.worktreeConfig", "true"],
    );
    assert_eq!(f.fetch().unwrap().moved, 1);
    // git ignores one it does not know in this format, and the app does not
    sh(&f.project(), &["config", "extensions.llama", "true"]);
    assert_eq!(f.fetch().unwrap_err(), UNKNOWN_EXTENSION);
}

/// A sign-in in `~/.netrc` is not used. The home folder is the whole program's, so the test runs itself again with another.
#[test]
fn a_sign_in_of_another_program_is_not_used() {
    const SERVER: &str = "FETCH_TEST_SERVER";
    if let Ok(at) = std::env::var(SERVER) {
        let f = Fix::new();
        let from = Source {
            url: format!("http://{at}/o/r.git"),
            protocol: "http",
        };
        let e = f.from(&from, NETWORK_TIME).unwrap_err();
        assert!(e.contains("did not let"), "{e}");
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let login = "machine 127.0.0.1 login someone password s3cret\n";
    for name in [".netrc", "_netrc"] {
        std::fs::write(home.path().join(name), login).unwrap();
    }
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = server.local_addr().unwrap().to_string();
    let (to, asked) = channel();
    std::thread::spawn(move || {
        for s in server.incoming() {
            let mut s = s.unwrap();
            let mut b = [0; 4096];
            let n = s.read(&mut b).unwrap_or(0);
            let _ = to.send(String::from_utf8_lossy(&b[..n]).to_lowercase());
            let _ = s.write_all(ASKS);
        }
    });
    let used = |all: Vec<String>| all.iter().any(|r| r.contains("authorization:"));
    // git by itself does use it
    let _ = Command::new("git")
        .args(["-c", "credential.helper=", "ls-remote"])
        .arg(format!("http://{at}/o/r.git"))
        .env("HOME", home.path())
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ASKPASS", "")
        .output();
    assert!(used(asked.try_iter().collect()));

    let out = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "fetch::tests::a_sign_in_of_another_program_is_not_used",
        ])
        .env(SERVER, &at)
        .env("HOME", home.path())
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success() && said.contains("1 passed"), "{said}");
    let all: Vec<String> = asked.try_iter().collect();
    assert!(!all.is_empty() && !used(all));
}

#[cfg(unix)]
#[test]
fn a_program_that_git_leaves_behind_does_not_hold_it_up() {
    let start = Instant::now();
    let mut c = Command::new("/bin/sh");
    c.args(["-c", "sleep 60 & exit 0"]);
    assert!(output(c, String::new(), Duration::from_secs(1)).is_err());
    assert!(start.elapsed() < Duration::from_secs(20));
}

#[cfg(unix)]
#[test]
fn a_program_that_is_out_of_time_can_clean_up() {
    let t = tempfile::tempdir().unwrap();
    let lock = t.path().join("x.lock");
    let mut c = Command::new("/bin/sh");
    let script = r#"trap 'rm "$0"; exit 1' TERM; : > "$0"; while :; do sleep 0.1; done"#;
    c.args(["-c", script]).arg(&lock);
    assert!(output(c, String::new(), Duration::from_secs(1)).is_err());
    assert!(!lock.exists());
}

#[test]
fn a_name_that_is_not_utf_8_is_left_alone() {
    let odd = |to: &str| format!("{to}queue/caf\u{fffd}");
    let one = |name: String| BTreeMap::from([(name, "1".to_string())]);
    let none = BTreeMap::new();
    assert_eq!(orders(&none, &one(odd(NEW))).0, "");
    assert_eq!(orders(&one(odd(TRACKING)), &none).0, "");
}
