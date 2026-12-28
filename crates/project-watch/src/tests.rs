use super::*;
use crate::pace::Every;
use project_core::events::CheckState;
use project_core::manifest::Visibility;
use project_core::Pr;
use std::fs;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

fn git(dir: &Path, args: &[&str]) {
    let ok = Command::new("git")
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

fn repository(root: impl AsRef<Path>, n: &str) {
    let dir = root.as_ref().join(n);
    fs::create_dir(&dir).unwrap();
    git(&dir, &["init", "-q", "-b", "main"]);
    fs::write(dir.join("ROADMAP.md"), "- [ ] One\n").unwrap();
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-qm", "first"]);
    let url = format!("https://github.com/o/{n}.git");
    git(&dir, &["remote", "add", "origin", &url]);
}

/// A folder with these repositories, each with one open row and an `origin` on GitHub.
fn folder(names: &[&str]) -> (tempfile::TempDir, String) {
    let t = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(t.path()).unwrap();
    for n in names {
        repository(&root, n);
    }
    let path = root.to_string_lossy().into_owned();
    (t, path)
}

fn fast() -> Times {
    let ms = Duration::from_millis;
    let every = |m| Every {
        motion: ms(m),
        quiet: ms(m),
        still: ms(m),
    };
    Times {
        peek: ms(30),
        local: every(60),
        github: every(100),
        work: ms(50),
        discover: ms(100),
        query_secs: 20,
    }
}

type Facts = Arc<Mutex<GithubFacts>>;
/// What the stand-in says of the checks, and until when it asks to wait.
type Rest = Arc<Mutex<(Option<Look>, Option<u64>)>>;

struct Watched {
    w: Watcher,
    events: Arc<Mutex<Vec<Event>>>,
    asked: Arc<AtomicUsize>,
    answer: Facts,
    rest: Rest,
}

/// A watcher whose GitHub names the commit in `head`, and what it was asked to save.
fn recorded(
    root: &str,
    head: Arc<Mutex<(String, CheckState)>>,
    save: impl Fn(usize) -> Result<Kept, String> + Send + Sync + 'static,
) -> (Watcher, Arc<Mutex<Vec<Head>>>, tempfile::TempDir) {
    let heads: Arc<Mutex<Vec<Head>>> = Arc::default();
    let list = heads.clone();
    let sources = Sources {
        landed: Box::new(move |q| {
            let count = {
                let mut l = list.lock().unwrap();
                l.push(q.head.clone());
                l.len()
            };
            save(count)
        }),
        ..only_github(move |q| {
            let (sha, checks) = head.lock().unwrap().clone();
            Answer {
                look: Some(Look {
                    branch_head: Some(sha),
                    branch: checks,
                    ..Default::default()
                }),
                ..plain(&q)
            }
        })
    };
    let data = tempfile::tempdir().unwrap();
    let to = Some(data.path().to_path_buf());
    let w = Watcher::start_with(to, |_| {}, sources, fast()).unwrap();
    w.watch(settings(root, true));
    (w, heads, data)
}

#[test]
fn what_landed_is_saved_once_for_each_head_and_again_when_its_checks_end() {
    let (_t, root) = folder(&["a"]);
    let head = Arc::new(Mutex::new(("1".to_string(), CheckState::Pending)));
    let (w, heads, _d) = recorded(&root, head.clone(), |_| Ok(Kept::Saved));
    let count = || heads.lock().unwrap().len();
    until("the first", || count() == 1);
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(count(), 1);
    *head.lock().unwrap() = ("1".into(), CheckState::Passed);
    until("its checks", || count() == 2);
    *head.lock().unwrap() = ("2".into(), CheckState::Passed);
    until("the next", || count() == 3);
    until("the time", || {
        w.snapshot().projects[0].recorded_at.is_some()
    });
    // not by itself in a pause
    w.pause(true);
    until("rest", || at_rest(&w));
    *head.lock().unwrap() = ("3".into(), CheckState::Passed);
    std::thread::sleep(Duration::from_millis(300));
    w.refresh(&w.snapshot().projects[0].path).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(count(), 3);
    w.pause(false);
    until("it after the pause", || count() == 4);
}

#[test]
fn a_wait_of_github_stops_the_saving_that_is_under_way() {
    let (_t, root) = folder(&["a", "b"]);
    let wait: Arc<Mutex<Option<u64>>> = Arc::default();
    let (say, begun) = (wait.clone(), Arc::new(AtomicUsize::new(0)));
    let (count, told) = (begun.clone(), Arc::new(AtomicUsize::new(0)));
    let stopped = told.clone();
    let sources = Sources {
        landed: Box::new(move |q| {
            count.fetch_add(1, Ordering::SeqCst);
            let end = Instant::now() + Duration::from_secs(20);
            while (q.go)() && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(5));
            }
            if !(q.go)() {
                stopped.fetch_add(1, Ordering::SeqCst);
            }
            Ok(Kept::Stopped)
        }),
        ..only_github(move |q| Answer {
            look: Some(Look {
                branch_head: Some("1".into()),
                ..Default::default()
            }),
            wait_until: *say.lock().unwrap(),
            ..plain(&q)
        })
    };
    let data = tempfile::tempdir().unwrap();
    let to = Some(data.path().to_path_buf());
    let w = Watcher::start_with(to, |_| {}, sources, fast()).unwrap();
    w.watch(settings(&root, true));
    until("it began", || begun.load(Ordering::SeqCst) == 1);
    *wait.lock().unwrap() = Some((millis() / 1000) as u64 + 3600);
    until("it was told", || told.load(Ordering::SeqCst) == 1);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(begun.load(Ordering::SeqCst), 1);
}

#[test]
fn a_record_that_cannot_be_written_is_said_and_tried_again() {
    let (_t, root) = folder(&["a"]);
    let head = Arc::new(Mutex::new(("1".to_string(), CheckState::Passed)));
    let full = Arc::new(AtomicUsize::new(1));
    let state = full.clone();
    let (w, heads, _d) = recorded(&root, head, move |_| match state.load(Ordering::SeqCst) {
        1 => Err("the disk is full".into()),
        _ => Ok(Kept::Saved),
    });
    let why = || w.snapshot().projects.first()?.record_error.clone();
    until("the reason", || {
        why().as_deref() == Some("the disk is full")
    });
    until("another try", || heads.lock().unwrap().len() > 1);
    full.store(0, Ordering::SeqCst);
    until("it saved", || {
        why().is_none() && w.snapshot().projects[0].recorded_at.is_some()
    });
}

/// GitHub's stand-in, with no sessions and no runner.
fn only_github(github: impl Fn(Ask) -> Answer + Send + Sync + 'static) -> Sources {
    Sources {
        github: Box::new(github),
        landed: Box::new(|_| Ok(Kept::Known)),
        sessions: Box::new(|| Ok(None)),
        runner: Box::new(|| Ok(None)),
    }
}

/// A watcher with a stand-in for GitHub, which answers for whatever `origin` the project has.
fn watched(root: &str, use_gh: bool, times: Times) -> Watched {
    let events = Arc::new(Mutex::new(Vec::new()));
    let asked = Arc::new(AtomicUsize::new(0));
    let answer: Facts = Arc::new(Mutex::new(GithubFacts {
        gh: "ok".into(),
        visibility: Visibility::Public,
        issues: Some(vec![]),
        ..Default::default()
    }));
    let rest: Rest = Arc::default();
    let (sink, count, give, more) = (events.clone(), asked.clone(), answer.clone(), rest.clone());
    let w = Watcher::start_with(
        None,
        move |e| sink.lock().unwrap().push(e),
        only_github(move |q| {
            count.fetch_add(1, Ordering::SeqCst);
            let (look, wait_until) = more.lock().unwrap().clone();
            Answer {
                facts: GithubFacts {
                    origin: project_core::scan::origin_config(q.root),
                    ..give.lock().unwrap().clone()
                },
                look,
                feed: None,
                wait_until,
                failed: false,
            }
        }),
        times,
    )
    .unwrap();
    w.watch(settings(root, use_gh));
    Watched {
        w,
        events,
        asked,
        answer,
        rest,
    }
}

fn settings(root: &str, use_gh: bool) -> Settings {
    Settings {
        root: root.into(),
        use_gh,
    }
}

fn until(what: &str, f: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !f() {
        assert!(Instant::now() < end, "never: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

impl Watched {
    fn known(&self, name: &str) -> Option<Update> {
        let all = self.w.snapshot().projects;
        all.into_iter().find(|u| u.path.ends_with(name))
    }

    fn project(&self, name: &str) -> Project {
        self.known(name).unwrap().project.unwrap()
    }

    fn settle(&self) {
        until("everything read", || {
            let s = self.w.snapshot();
            s.list.is_some_and(|l| l.found.is_some())
                && s.projects.iter().all(|u| !u.waiting && u.project.is_some())
        });
    }
}

fn pr(number: u32) -> Pr {
    Pr {
        number,
        title: "A change".into(),
        branch: "main".into(),
        fork: false,
        is_draft: false,
        url: String::new(),
        updated_at: String::new(),
        author: String::new(),
    }
}

#[test]
fn a_commit_shows_by_itself_and_an_idle_project_is_not_scanned() {
    let (_t, root) = folder(&["a", "b"]);
    let x = watched(&root, false, fast());
    x.settle();
    let scans = x.w.scans();
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(x.w.scans(), scans, "idle");
    let seen = x.events.lock().unwrap().len();

    let a = Path::new(&root).join("a");
    fs::write(a.join("ROADMAP.md"), "- [x] One\n- [ ] Two\n").unwrap();
    git(&a, &["commit", "-qam", "second"]);
    until("the new row", || x.project("a").items.len() == 2);
    until("the event", || x.events.lock().unwrap().len() > seen);
    for e in &x.events.lock().unwrap()[seen..] {
        let Event::Project(u) = e else {
            panic!("the list did not change")
        };
        assert!(
            Path::new(&u.path).ends_with("a"),
            "only what changed is sent"
        );
    }
    assert_eq!(x.asked.load(Ordering::SeqCst), 0, "the switch is off");
}

#[test]
fn a_commit_shows_before_the_full_look_is_due() {
    let (_t, root) = folder(&["a"]);
    let slow = Duration::from_secs(3600);
    let every = Every {
        motion: slow,
        quiet: slow,
        still: slow,
    };
    let x = watched(
        &root,
        false,
        Times {
            local: every,
            ..fast()
        },
    );
    x.settle();
    let head = x.project("a").head;
    let a = Path::new(&root).join("a");
    git(&a, &["commit", "-q", "--allow-empty", "-m", "second"]);
    until("the commit", || x.project("a").head != head);
}

#[test]
fn a_local_change_asks_github_nothing_and_keeps_what_it_said() {
    let (_t, root) = folder(&["a"]);
    let slow = Duration::from_secs(3600);
    let github = Every {
        motion: slow,
        quiet: slow,
        still: slow,
    };
    let x = watched(&root, true, Times { github, ..fast() });
    x.answer.lock().unwrap().prs = vec![pr(7)];
    x.w.watch(settings(&root, true));
    x.settle();
    until("the pull request", || x.project("a").prs.len() == 1);
    let asked = x.asked.load(Ordering::SeqCst);

    let a = Path::new(&root).join("a");
    fs::write(a.join("ROADMAP.md"), "- [ ] One\n- [ ] Two\n").unwrap();
    until("the new row", || x.project("a").items.len() == 2);
    let p = x.project("a");
    assert_eq!((p.prs.len(), p.gh.as_str()), (1, "ok"));
    assert_eq!(p.github_visibility, Visibility::Public);
    assert_eq!(p.branches[0].pr, Some(7));
    assert_eq!(x.asked.load(Ordering::SeqCst), asked);
}

const HOUR: Every = Every {
    motion: Duration::from_secs(3600),
    quiet: Duration::from_secs(3600),
    still: Duration::from_secs(3600),
};

#[test]
fn a_scan_that_is_owed_waits_for_the_next_full_look() {
    let (_t, root) = folder(&["a"]);
    let x = watched(
        &root,
        true,
        Times {
            local: HOUR,
            ..fast()
        },
    );
    x.settle();
    let path = Path::new(&root).join("a").to_string_lossy().into_owned();
    // as after a scan that failed with new answers in hand
    {
        let mut st = x.w.0.lock();
        let e = st.entries.get_mut(&path).unwrap();
        e.scan = true;
        e.look_due = Instant::now() + Duration::from_millis(400);
    }
    let scans = x.w.scans();
    until("the scan", || x.w.scans() > scans);
}

#[cfg(unix)]
#[test]
fn an_answer_that_comes_during_a_look_is_shown() {
    use std::os::unix::fs::PermissionsExt;
    let (_t, root) = folder(&["a"]);
    let a = Path::new(&root).join("a");
    let hook = Path::new(&root).join("slow.sh");
    fs::write(&hook, "#!/bin/sh\nsleep 0.2\nexit 1\n").unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    git(&a, &["config", "core.fsmonitor", hook.to_str().unwrap()]);
    let x = watched(
        &root,
        true,
        Times {
            local: HOUR,
            ..fast()
        },
    );
    x.settle();
    let path = a.to_string_lossy().into_owned();
    x.w.on_screen(Some(path.clone()));
    until("a look under way", || x.w.0.lock().entries[&path].looking);
    x.answer.lock().unwrap().prs = vec![pr(9)];
    until("the pull request", || x.project("a").prs.len() == 1);
}

#[test]
fn the_first_answer_of_github_is_no_change_of_the_project() {
    let (_t, root) = folder(&["a"]);
    let x = watched(&root, true, fast());
    until("the answer", || {
        x.known("a")
            .and_then(|u| u.project)
            .is_some_and(|p| p.gh == "ok")
    });
    let changed = |x: &Watched| {
        let st = x.w.0.lock();
        st.entries.values().any(|e| e.changed_at.is_some())
    };
    assert!(!changed(&x));
    x.answer.lock().unwrap().prs = vec![pr(9)];
    until("the pull request", || x.project("a").prs.len() == 1);
    assert!(changed(&x));
}

#[test]
fn another_origin_drops_what_github_said_until_it_is_asked_again() {
    let (_t, root) = folder(&["a"]);
    let x = watched(&root, true, fast());
    x.answer.lock().unwrap().prs = vec![pr(7)];
    until("the pull request", || {
        x.known("a")
            .and_then(|u| u.project)
            .is_some_and(|p| p.prs.len() == 1)
    });
    x.answer.lock().unwrap().prs = vec![pr(8)];
    x.answer.lock().unwrap().visibility = Visibility::Private;
    let start = x.events.lock().unwrap().len();
    let a = Path::new(&root).join("a");
    git(
        &a,
        &[
            "remote",
            "set-url",
            "origin",
            "https://github.com/o/other.git",
        ],
    );
    until("the other repository", || {
        let p = x.project("a");
        p.remote.as_deref() == Some("https://github.com/o/other.git") && p.gh == "ok"
    });
    // never the old repository's answers beside the new address
    for e in &x.events.lock().unwrap()[start..] {
        if let Event::Project(u) = e {
            if let Some(p) = u
                .project
                .as_ref()
                .filter(|p| p.remote.as_deref() == Some("https://github.com/o/other.git"))
            {
                assert!(p.prs.iter().all(|x| x.number == 8));
                assert_ne!(p.github_visibility, Visibility::Public);
            }
        }
    }
}

#[test]
fn a_failed_question_keeps_the_pull_requests_and_says_so() {
    let (_t, root) = folder(&["a"]);
    let x = watched(&root, true, fast());
    x.answer.lock().unwrap().prs = vec![pr(7)];
    until("the pull request", || {
        x.known("a")
            .and_then(|u| u.project)
            .is_some_and(|p| p.prs.len() == 1)
    });
    *x.answer.lock().unwrap() = GithubFacts {
        gh: "error: no network".into(),
        ..Default::default()
    };
    until("the failure", || {
        x.known("a").unwrap().github_error.is_some()
    });
    until("the scan with it", || {
        x.project("a").gh.starts_with("error")
    });
    let u = x.known("a").unwrap();
    let p = u.project.unwrap();
    assert_eq!(p.prs.len(), 1);
    assert!(u.github_at.is_some());
    // "public" was not confirmed again
    assert_eq!(p.github_visibility, Visibility::Unknown);
}

#[test]
fn turning_the_switch_off_stops_the_questions_and_drops_the_answers() {
    let (_t, root) = folder(&["a"]);
    let x = watched(&root, true, fast());
    x.answer.lock().unwrap().prs = vec![pr(7)];
    until("the pull request", || {
        x.known("a")
            .and_then(|u| u.project)
            .is_some_and(|p| p.prs.len() == 1)
    });
    x.w.watch(settings(&root, false));
    until("no answers", || x.project("a").gh == "off");
    let asked = x.asked.load(Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(x.asked.load(Ordering::SeqCst), asked);
    let p = x.project("a");
    assert!(p.prs.is_empty());
    assert_eq!(p.github_visibility, Visibility::Unknown);
}

// a folder that git is reading cannot be moved on Windows
#[cfg(unix)]
#[test]
fn a_new_and_a_removed_project_are_noticed() {
    let (_t, root) = folder(&["a"]);
    let x = watched(&root, false, fast());
    x.settle();
    let b = Path::new(&root).join("b");
    fs::create_dir(&b).unwrap();
    git(&b, &["init", "-q"]);
    until("the new project", || {
        x.known("b").is_some_and(|u| u.project.is_some())
    });
    fs::remove_dir_all(&b).unwrap();
    until("the removal", || x.known("b").is_none());

    fs::rename(&root, format!("{root}-moved")).unwrap();
    until("the missing folder", || {
        x.w.snapshot().list.unwrap().error.is_some()
    });
    // what was known stays, and says that it cannot be read
    until("the project's error", || {
        x.known("a").unwrap().error.is_some()
    });
    assert!(x.known("a").unwrap().project.is_some());
    fs::rename(format!("{root}-moved"), &root).unwrap();
    until("the folder again", || {
        x.w.snapshot().list.unwrap().error.is_none() && x.known("a").unwrap().error.is_none()
    });
}

#[test]
fn another_folder_replaces_everything() {
    let (_t, one) = folder(&["a"]);
    let (_u, two) = folder(&["b"]);
    let x = watched(&one, false, fast());
    x.settle();
    let first = x.w.snapshot().list.unwrap().generation;
    x.w.watch(settings(&two, false));
    // nothing of the first is left; the second can be there already
    assert!(x.known("a").is_none());
    until("the other folder", || {
        x.known("b").is_some_and(|u| u.project.is_some())
    });
    let s = x.w.snapshot();
    assert_eq!(s.projects.len(), 1);
    assert!(s.projects[0].generation > first);
}

#[test]
fn a_refresh_ends_when_both_parts_were_read_again() {
    let (_t, root) = folder(&["a"]);
    let hour = Duration::from_secs(3600);
    let never = Every {
        motion: hour,
        quiet: hour,
        still: hour,
    };
    let times = Times {
        peek: hour,
        local: never,
        github: never,
        ..fast()
    };
    let x = watched(&root, true, times);
    x.settle();
    let a = Path::new(&root).join("a");
    fs::write(a.join("ROADMAP.md"), "- [ ] One\n- [ ] Two\n").unwrap();
    x.answer.lock().unwrap().prs = vec![pr(9)];
    x.w.refresh(&a.to_string_lossy()).unwrap();
    let u = x.known("a").unwrap();
    let p = u.project.unwrap();
    assert_eq!((p.items.len(), p.prs.len(), u.waiting), (2, 1, false));
    assert!(x.w.refresh("/elsewhere").is_err());
}

#[cfg(unix)]
#[test]
fn a_git_that_hangs_stops_only_its_own_project() {
    use std::os::unix::fs::PermissionsExt;
    let names = ["a", "b", "c", "d", "e", "ok"];
    let (_t, root) = folder(&names);
    let hook = Path::new(&root).join("hang.sh");
    fs::write(&hook, "#!/bin/sh\nexec sleep 30\n").unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    // more of them than looks that run at once
    for n in &names[..5] {
        let dir = Path::new(&root).join(n);
        git(&dir, &["config", "core.fsmonitor", hook.to_str().unwrap()]);
    }
    let x = watched(
        &root,
        false,
        Times {
            query_secs: 1,
            ..fast()
        },
    );
    until("the healthy project", || {
        x.known("ok").is_some_and(|u| u.project.is_some())
    });
    until("the others say why", || {
        names[..5].iter().all(|n| {
            x.known(n)
                .and_then(|u| u.error)
                .is_some_and(|e| e.contains("timed out"))
        })
    });
}

fn look(branch: CheckState) -> Option<Look> {
    Some(Look {
        branch,
        ..Default::default()
    })
}

#[test]
fn checks_are_sent_without_a_scan_and_go_when_they_are_not_read() {
    let (_t, root) = folder(&["a"]);
    let x = watched(&root, true, fast());
    x.settle();
    x.rest.lock().unwrap().0 = look(CheckState::Pending);
    until("the look", || x.known("a").unwrap().github.is_some());
    // the scan for the first answer
    until("the scan", || x.project("a").gh == "ok");
    let scans = x.w.scans();
    x.rest.lock().unwrap().0 = look(CheckState::Passed);
    let branch = |x: &Watched| x.known("a").unwrap().github.map(|g| g.branch);
    until("the new result", || branch(&x) == Some(CheckState::Passed));
    assert_eq!(x.w.scans(), scans);
    x.rest.lock().unwrap().0 = None;
    until("not known", || branch(&x).is_none());

    x.rest.lock().unwrap().0 = look(CheckState::Passed);
    until("the look again", || branch(&x).is_some());
    x.w.watch(settings(&root, false));
    assert!(branch(&x).is_none(), "the switch is off");
}

#[test]
fn a_wait_holds_every_repository_but_not_the_owner() {
    let (_t, root) = folder(&["a", "b"]);
    let x = watched(&root, true, fast());
    x.rest.lock().unwrap().0 = look(CheckState::Passed);
    x.settle();
    until("both looks", || {
        x.w.snapshot().projects.iter().all(|u| u.github.is_some())
    });
    let until_when = millis() as u64 / 1000 + 3600;
    x.rest.lock().unwrap().1 = Some(until_when);
    until("the wait", || {
        x.w.snapshot().list.unwrap().github_wait == Some(until_when as i64 * 1000)
    });
    // questions that were under way
    std::thread::sleep(Duration::from_millis(200));
    let asked = x.asked.load(Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(x.asked.load(Ordering::SeqCst), asked);

    // what the owner refreshes is asked, its checks too: an old "passed" does not stay
    x.answer.lock().unwrap().prs = vec![pr(9)];
    x.rest.lock().unwrap().0 = look(CheckState::Unknown);
    let a = Path::new(&root).join("a").to_string_lossy().into_owned();
    x.w.refresh(&a).unwrap();
    assert_eq!(x.asked.load(Ordering::SeqCst), asked + 1);
    assert_eq!(x.project("a").prs.len(), 1);
    let branch = |name| x.known(name).unwrap().github.unwrap().branch;
    assert_eq!(branch("a"), CheckState::Unknown);
    assert_eq!(branch("b"), CheckState::Passed);

    // neither a scan of everything nor a new project asks, and nothing is left waiting
    x.w.watch(settings(&root, true));
    repository(&root, "c");
    x.w.0.lock().discover_due = Some(Instant::now());
    x.w.0.wake.notify_all();
    until("the new project", || {
        x.known("c").is_some_and(|c| c.project.is_some())
            && x.w.snapshot().projects.iter().all(|p| !p.waiting)
    });
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(x.asked.load(Ordering::SeqCst), asked + 1);

    // over: everything is asked again
    x.rest.lock().unwrap().1 = None;
    x.w.0.lock().github_wait = Some((Instant::now() + REFRESH, millis()));
    x.w.0.wake.notify_all();
    until("the end of the wait", || {
        x.w.snapshot().list.unwrap().github_wait.is_none()
            && x.asked.load(Ordering::SeqCst) > asked + 2
    });
}

#[test]
fn turning_the_switch_off_stops_a_question_that_is_under_way() {
    let (_t, root) = folder(&["a"]);
    let stopped = Arc::new(AtomicUsize::new(0));
    let begun = Arc::new(AtomicUsize::new(0));
    let (seen, asked) = (stopped.clone(), begun.clone());
    let w = Watcher::start_with(
        None,
        |_| {},
        only_github(move |q| {
            asked.fetch_add(1, Ordering::SeqCst);
            until("the stop", || !(q.go)());
            seen.fetch_add(1, Ordering::SeqCst);
            Answer::default()
        }),
        fast(),
    )
    .unwrap();
    w.watch(settings(&root, true));
    until("the question", || begun.load(Ordering::SeqCst) == 1);
    w.watch(settings(&root, false));
    until("the end", || stopped.load(Ordering::SeqCst) == 1);
}

#[test]
fn an_answer_about_the_origin_before_is_dropped() {
    let (_t, root) = folder(&["a"]);
    // 0: answer, 1: hold the answer back, 2: one is held back
    let gate = Arc::new(AtomicUsize::new(0));
    let hold = gate.clone();
    let w = Watcher::start_with(
        None,
        |_| {},
        only_github(move |q| {
            let origin = project_core::scan::origin_config(q.root);
            let first = origin.contains("o/a");
            let none = !origin.contains("o/");
            if (first || none) && hold.load(Ordering::SeqCst) == 1 {
                hold.store(2, Ordering::SeqCst);
                until("the gate", || hold.load(Ordering::SeqCst) == 3 || !(q.go)());
            }
            Answer {
                facts: GithubFacts {
                    origin,
                    repo: Some("o/r".into()),
                    gh: "ok".into(),
                    issues: Some(vec![]),
                    ..Default::default()
                },
                look: look(if first {
                    CheckState::Failed
                } else {
                    CheckState::Passed
                }),
                ..Default::default()
            }
        }),
        fast(),
    )
    .unwrap();
    w.watch(settings(&root, true));
    let shown = || w.snapshot().projects.first().and_then(|p| p.github.clone());
    let gh = || {
        let p = w
            .snapshot()
            .projects
            .first()
            .and_then(|p| p.project.clone());
        p.map(|p| p.gh).unwrap_or_default()
    };
    until("the first answer", || shown().is_some() && gh() == "ok");
    gate.store(1, Ordering::SeqCst);
    until("a question", || gate.load(Ordering::SeqCst) == 2);
    let dir = Path::new(&root).join("a");
    git(
        &dir,
        &["remote", "set-url", "origin", "https://github.com/o/b.git"],
    );
    until("the change", || shown().is_none());
    gate.store(3, Ordering::SeqCst);
    until("an answer", || shown().is_some());
    assert_eq!(shown().unwrap().branch, CheckState::Passed);

    // and with no origin at all, what was known goes before anything is asked
    until("the facts", || gh() == "ok");
    gate.store(1, Ordering::SeqCst);
    git(&dir, &["remote", "remove", "origin"]);
    until("the checks go", || shown().is_none());
}

fn session(cwd: &Path, status: &str) -> project_core::sessions::Session {
    project_core::sessions::Session {
        pid: 1,
        cwd: cwd.to_string_lossy().into_owned(),
        name: "a name".into(),
        session_id: String::new(),
        started_at_ms: 0,
        status: status.into(),
        waiting_for: None,
    }
}

fn job(repository: &str, state: &str) -> runner_link::JobSummary {
    runner_link::JobSummary {
        id: 4,
        repository: repository.into(),
        item_id: "i1".into(),
        state: state.into(),
        pr: None,
        updated_at: 0,
        stopped_at: None,
    }
}

#[test]
fn sessions_and_jobs_show_by_themselves_and_a_failure_keeps_them() {
    let (_t, root) = folder(&["a", "b"]);
    let listed: Arc<Mutex<Listed>> = Arc::new(Mutex::new(Ok(None)));
    let status: Arc<Mutex<Status>> = Arc::new(Mutex::new(Ok(None)));
    let events = Arc::new(Mutex::new(0));
    let (l, s, n) = (listed.clone(), status.clone(), events.clone());
    let w = Watcher::start_with(
        None,
        move |e| *n.lock().unwrap() += i32::from(matches!(e, Event::Work(_))),
        Sources {
            sessions: Box::new(move || l.lock().unwrap().clone()),
            runner: Box::new(move || s.lock().unwrap().clone()),
            ..only_github(|_| Answer::default())
        },
        fast(),
    )
    .unwrap();
    w.watch(settings(&root, false));
    let work = || w.snapshot().work.unwrap_or_default();
    until("a first list", || work().sessions.read_at.is_some());
    assert_eq!((work().sessions.found, work().runner.found), (None, None));
    // nothing new, nothing sent
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(*events.lock().unwrap(), 1);

    let a = Path::new(&root).join("a");
    let outside = std::env::temp_dir();
    *listed.lock().unwrap() = Ok(Some(vec![
        project_core::sessions::Session {
            session_id: "s-1".into(),
            ..session(&a, "waiting")
        },
        session(&outside, "waiting"),
        session(&outside, "something new"),
    ]));
    *status.lock().unwrap() = Ok(Some((
        vec![
            job("O/B", "building"),
            job("o/b", "done"),
            job("x/y", "queued"),
        ],
        false,
    )));
    until("the session", || work().sessions.found.is_some());
    let found = work().sessions.found.unwrap();
    assert_eq!(found.list.len(), 1);
    assert_eq!(found.list[0].path, a.to_string_lossy());
    assert_eq!(found.list[0].branch.as_deref(), Some("main"));
    assert_eq!(found.list[0].session_id, "s-1");
    assert_eq!((found.elsewhere.waiting, found.elsewhere.unknown), (1, 1));
    let b = Path::new(&root).join("b").to_string_lossy().into_owned();
    until("the jobs", || {
        let jobs = work().runner.found.unwrap_or_default().list;
        jobs.iter().map(|j| j.path.clone()).collect::<Vec<_>>() == [Some(b.clone()), None]
    });
    until("both in motion", || {
        w.0.lock().entries.values().all(|e| e.worked_on)
    });

    *listed.lock().unwrap() = Err("no".into());
    w.refresh_work().unwrap();
    let now = work().sessions;
    assert_eq!(now.error.as_deref(), Some("no"));
    assert_eq!(now.found.map(|f| f.list.len()), Some(1));

    // another folder: nothing of it is known
    let (_other, other) = folder(&["c"]);
    *listed.lock().unwrap() = Ok(Some(vec![session(&a, "busy")]));
    w.watch(settings(&other, false));
    until("the new folder", || work().sessions.found.is_some());
    let found = work().sessions.found.unwrap();
    assert_eq!((found.list.len(), found.elsewhere.busy), (0, 1));
}

#[test]
fn a_job_finds_its_project_as_soon_as_that_is_read() {
    let (_t, root) = folder(&["a", "b"]);
    // a second clone of the same repository, whose name sorts first and whose commit is older
    let (a, b) = (Path::new(&root).join("a"), Path::new(&root).join("b"));
    git(
        &a,
        &["remote", "set-url", "origin", "https://github.com/o/b.git"],
    );
    fs::write(b.join("new.txt"), "x").unwrap();
    std::thread::sleep(Duration::from_millis(1100));
    git(&b, &["add", "."]);
    git(&b, &["commit", "-q", "-m", "newer"]);
    let w = Watcher::start_with(
        None,
        |_| {},
        Sources {
            runner: Box::new(|| Ok(Some((vec![job("o/b", "needs decision")], false)))),
            ..only_github(|_| Answer::default())
        },
        Times {
            // no second listing by itself
            work: Duration::from_secs(600),
            ..fast()
        },
    )
    .unwrap();
    w.watch(settings(&root, false));
    until("the job's project", || {
        let jobs = w.snapshot().work.and_then(|w| w.runner.found);
        jobs.is_some_and(|j| j.list[0].path.as_deref() == Some(&*b.to_string_lossy()))
    });
}

/// An answer about the `origin` that the project has.
fn plain(q: &Ask) -> Answer {
    Answer {
        facts: GithubFacts {
            gh: "ok".into(),
            origin: project_core::scan::origin_config(q.root),
            ..Default::default()
        },
        ..Default::default()
    }
}

/// As [`plain`], with nothing missing: an answer without the issues counts as a failed one and is asked for again.
fn whole(q: &Ask) -> Answer {
    let mut answer = plain(q);
    answer.facts.issues = Some(vec![]);
    answer
}

/// Nothing runs that began before.
fn at_rest(w: &Watcher) -> bool {
    let st = w.0.lock();
    let busy = st.discovering || st.listening || st.looks + st.questions > 0;
    !busy && !st.entries.values().any(|e| e.waiting(st.paused))
}

fn commit(root: &str, name: &str) {
    let dir = Path::new(root).join(name);
    fs::write(dir.join("ROADMAP.md"), "- [x] One\n- [ ] Two\n").unwrap();
    git(&dir, &["commit", "-qam", "second"]);
}

#[test]
fn a_pause_stops_what_is_read_by_itself_and_not_what_the_owner_asks_for() {
    let (_t, root) = folder(&["a"]);
    let x = watched(&root, true, fast());
    x.settle();
    x.w.pause(true);
    until("rest", || at_rest(&x.w));
    let reads = || (x.w.scans(), x.asked.load(Ordering::SeqCst));
    let before = reads();
    commit(&root, "a");
    repository(&root, "b");
    // several times every interval
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(reads(), before);
    assert_eq!(x.project("a").items.len(), 1);

    let a = Path::new(&root).join("a").to_string_lossy().into_owned();
    x.w.refresh(&a).unwrap();
    until("the refresh", || x.project("a").items.len() == 2);
    assert!(x.asked.load(Ordering::SeqCst) > before.1);
    x.w.refresh_work().unwrap();

    until("rest", || at_rest(&x.w));
    assert!(x.known("b").is_none());
    x.w.pause(false);
    until("the new project", || x.known("b").is_some());
}

#[test]
fn an_app_that_starts_paused_reads_nothing_until_scan_and_then_once() {
    let (_t, root) = folder(&["a"]);
    let asked = Arc::new(AtomicUsize::new(0));
    let count = asked.clone();
    let github = only_github(move |q| {
        count.fetch_add(1, Ordering::SeqCst);
        plain(&q)
    });
    let w = Watcher::start_with(None, |_| {}, github, fast()).unwrap();
    w.pause(true);
    w.watch_saved(settings(&root, true));
    std::thread::sleep(Duration::from_millis(400));
    let list = w.snapshot().list.unwrap();
    assert!(list.paused && !list.searching && list.found.is_none());
    assert_eq!((w.scans(), asked.load(Ordering::SeqCst)), (0, 0));

    w.watch(settings(&root, true));
    assert!(w.snapshot().list.unwrap().searching);
    until("the project", || {
        w.snapshot().projects.iter().any(|p| p.project.is_some())
    });
    until("rest", || at_rest(&w));
    let reads = (w.scans(), asked.load(Ordering::SeqCst));
    assert!(reads.1 > 0);
    commit(&root, "a");
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!((w.scans(), asked.load(Ordering::SeqCst)), reads);
    assert!(!w.snapshot().list.unwrap().searching);
}

#[test]
fn a_question_that_a_pause_breaks_off_changes_nothing() {
    let (_t, root) = folder(&["a"]);
    let asked = Arc::new(AtomicUsize::new(0));
    let count = asked.clone();
    let github = only_github(move |q| {
        // the first one is the owner's, the next ones last until they are told to stop
        if count.fetch_add(1, Ordering::SeqCst) == 0 {
            return Answer {
                look: look(CheckState::Passed),
                ..plain(&q)
            };
        }
        while (q.go)() {
            std::thread::sleep(Duration::from_millis(5));
        }
        Answer {
            failed: true,
            ..plain(&q)
        }
    });
    let w = Watcher::start_with(None, |_| {}, github, fast()).unwrap();
    w.watch(settings(&root, true));
    until("a question by itself", || asked.load(Ordering::SeqCst) == 2);
    w.pause(true);
    until("rest", || at_rest(&w));
    let kept = w.snapshot().projects[0].github.clone().unwrap();
    assert_eq!(kept.branch, CheckState::Passed);
    w.pause(false);
    until("the next question", || asked.load(Ordering::SeqCst) == 3);
}

#[test]
fn a_pause_in_the_first_round_leaves_the_rest_unread_until_it_ends() {
    let names = ["a", "b", "c", "d", "e", "f", "g", "h"];
    let (_t, root) = folder(&names);
    let asked = Arc::new(AtomicUsize::new(0));
    let open = Arc::new(AtomicUsize::new(0));
    let (count, gate) = (asked.clone(), open.clone());
    let github = only_github(move |q| {
        count.fetch_add(1, Ordering::SeqCst);
        while gate.load(Ordering::SeqCst) == 0 && (q.go)() {
            std::thread::sleep(Duration::from_millis(5));
        }
        plain(&q)
    });
    let w = Watcher::start_with(None, |_| {}, github, fast()).unwrap();
    w.watch_saved(settings(&root, true));
    until("the first questions", || {
        asked.load(Ordering::SeqCst) == QUESTIONS
    });
    w.pause(true);
    until("rest", || at_rest(&w) && w.0.lock().looks == 0);
    // they were told to stop, and the others are not begun
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(asked.load(Ordering::SeqCst), QUESTIONS);
    assert!(w.snapshot().projects.iter().all(|p| !p.waiting));

    open.store(1, Ordering::SeqCst);
    w.pause(false);
    until("all of them", || {
        let all = w.snapshot().projects;
        let read = |p: &Update| p.project.as_ref().is_some_and(|p| p.gh == "ok");
        all.len() == names.len() && all.iter().all(read)
    });
}

#[test]
fn what_a_scan_in_a_pause_asked_of_github_comes_after_its_wait() {
    let (_t, root) = folder(&["a", "b", "c", "d", "e", "f"]);
    let asked = Arc::new(AtomicUsize::new(0));
    let count = asked.clone();
    let github = only_github(move |q| {
        let first = count.fetch_add(1, Ordering::SeqCst) == 0;
        Answer {
            wait_until: first.then(|| millis() as u64 / 1000 + 2),
            ..whole(&q)
        }
    });
    let w = Watcher::start_with(None, |_| {}, github, fast()).unwrap();
    w.pause(true);
    w.watch(settings(&root, true));
    until("every answer", || {
        let all = w.snapshot().projects;
        let read = |p: &Update| p.project.as_ref().is_some_and(|p| p.gh == "ok");
        all.len() == 6 && all.iter().all(read)
    });
    until("rest", || at_rest(&w));
    let reads = asked.load(Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(asked.load(Ordering::SeqCst), reads);
}

#[test]
fn a_scan_during_a_search_is_read_also_when_a_pause_follows() {
    let (_t, root) = folder(&["a"]);
    let w = Watcher::start_with(None, |_| {}, only_github(|q| plain(&q)), fast()).unwrap();
    w.watch_saved(settings(&root, true));
    // as fast as a hand is not: the search may still run, or have ended
    w.watch(settings(&root, true));
    w.pause(true);
    until("the project", || {
        let all = w.snapshot().projects;
        let read = |p: &Update| p.project.as_ref().is_some_and(|p| p.gh == "ok");
        !all.is_empty() && all.iter().all(read)
    });
}

#[test]
fn a_question_on_its_way_when_github_asks_to_wait_is_not_asked_again() {
    let (_t, root) = folder(&["a", "b"]);
    let asked = Arc::new(AtomicUsize::new(0));
    let (count, both) = (asked.clone(), Arc::new(std::sync::Barrier::new(2)));
    let told = Arc::new(AtomicUsize::new(0));
    let tell = told.clone();
    let github = only_github(move |q| {
        let n = count.fetch_add(1, Ordering::SeqCst);
        if n < 2 {
            both.wait();
        }
        if n == 1 {
            // answers once the other one's wait is known
            while tell.load(Ordering::SeqCst) == 0 {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        Answer {
            wait_until: (n == 0).then(|| millis() as u64 / 1000 + 2),
            ..whole(&q)
        }
    });
    let w = Watcher::start_with(None, |_| {}, github, fast()).unwrap();
    w.pause(true);
    w.watch(settings(&root, true));
    until("the wait", || w.0.lock().github_wait.is_some());
    told.store(1, Ordering::SeqCst);
    until("the wait is over", || {
        at_rest(&w) && w.0.lock().github_wait.is_none()
    });
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(asked.load(Ordering::SeqCst), 2);
}

#[test]
fn a_question_on_its_way_that_then_fails_is_asked_after_the_wait() {
    let (_t, root) = folder(&["a", "b"]);
    let asked = Arc::new(AtomicUsize::new(0));
    let (count, both) = (asked.clone(), Arc::new(std::sync::Barrier::new(2)));
    let told = Arc::new(AtomicUsize::new(0));
    let tell = told.clone();
    let github = only_github(move |q| {
        let n = count.fetch_add(1, Ordering::SeqCst);
        if n < 2 {
            both.wait();
        }
        let mut answer = whole(&q);
        if n == 1 {
            while tell.load(Ordering::SeqCst) == 0 {
                std::thread::sleep(Duration::from_millis(5));
            }
            answer.facts.gh = "error: refused".into();
        }
        answer.wait_until = (n == 0).then(|| millis() as u64 / 1000 + 2);
        answer
    });
    let w = Watcher::start_with(None, |_| {}, github, fast()).unwrap();
    w.pause(true);
    w.watch(settings(&root, true));
    until("the wait", || w.0.lock().github_wait.is_some());
    told.store(1, Ordering::SeqCst);
    until("both answers", || {
        let all = w.snapshot().projects;
        let read = |p: &Update| p.project.as_ref().is_some_and(|p| p.gh == "ok");
        all.len() == 2 && all.iter().all(read)
    });
    assert_eq!(asked.load(Ordering::SeqCst), 3);
}
