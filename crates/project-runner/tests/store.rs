use project_runner::adapter::Tokens;
use project_runner::settings::{settings_file, Off};
use project_runner::state::{DecisionReason, Event, FailReason, State};
use project_runner::store::{database_file, Approval, Error, Job, Store};
use rusqlite::Connection;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Barrier};

fn enable(dir: &Path, repos: &[&str]) {
    let list = serde_json::to_string(repos).unwrap();
    fs::write(
        settings_file(dir),
        format!(r#"{{"enabled":true,"repositories":{list}}}"#),
    )
    .unwrap();
}

const REPOS: &[&str] = &["o/a", "o/b", "o/c", "o/d"];

fn setup() -> (tempfile::TempDir, Store) {
    let d = tempfile::tempdir().unwrap();
    enable(d.path(), REPOS);
    let s = Store::open(d.path()).unwrap();
    (d, s)
}

fn approval<'a>(repo: &'a str, text: &'a str) -> Approval<'a> {
    Approval {
        repository: repo,
        item_id: "i1",
        tracker_file: "ROADMAP.md",
        name: text,
        short_text: text,
        item_text: text,
        others: &[],
        prompt: b"prompt",
    }
}

fn queue(s: &mut Store, repo: &str, text: &str) -> i64 {
    s.approve(&approval(repo, text), 1).unwrap()
}

/// Launches with whichever of the tests' row texts the job was approved with.
fn launch(s: &mut Store, id: i64, now: i64) -> Result<Job, Error> {
    let text = ["one", "two", "running"]
        .into_iter()
        .find(|t| {
            s.approval_matches(id, "ROADMAP.md", t, b"prompt")
                .unwrap_or(false)
        })
        .unwrap_or("one");
    s.launch(id, "ROADMAP.md", text, b"prompt", now)
}

fn fix(s: &mut Store, id: i64, text: &str, now: i64) -> Result<Job, Error> {
    s.request_fix(id, "ROADMAP.md", text, b"prompt", now)
}

fn to_pr_open(s: &mut Store, id: i64) {
    launch(s, id, 2).unwrap();
    for e in [Event::AgentStarted, Event::PrOpened { number: 5 }] {
        s.apply(id, e, 2).unwrap();
    }
}

fn raw(dir: &Path) -> Connection {
    Connection::open(database_file(dir)).unwrap()
}

fn count(dir: &Path, table: &str) -> i64 {
    raw(dir)
        .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}

#[test]
fn does_nothing_while_off() {
    let d = tempfile::tempdir().unwrap();
    for settings in [None, Some("nonsense"), Some(r#"{"enabled":false}"#)] {
        if let Some(text) = settings {
            fs::write(settings_file(d.path()), text).unwrap();
        }
        assert!(matches!(Store::open(d.path()), Err(Error::Off(_))));
        assert!(matches!(
            Store::open_read_only(d.path()),
            Err(Error::Off(_))
        ));
        assert!(!database_file(d.path()).exists());
    }
}

#[test]
fn turning_off_or_dropping_a_repository_stops_new_agents() {
    let (d, mut s) = setup();
    let id = queue(&mut s, "o/a", "one");
    enable(d.path(), &["o/b"]);
    assert!(matches!(launch(&mut s, id, 2), Err(Error::NotEnabled)));
    assert!(matches!(
        s.approve(&approval("o/a", "two"), 2),
        Err(Error::NotEnabled)
    ));
    fs::remove_file(settings_file(d.path())).unwrap();
    assert!(matches!(
        launch(&mut s, id, 2),
        Err(Error::Off(Off::Missing))
    ));
    assert_eq!(s.job(id).unwrap().state, State::Queued);
    // The owner can still stop a job.
    s.apply(id, Event::Park, 3).unwrap();
}

#[test]
fn a_job_runs_to_done_with_events_and_audit() {
    let (d, mut s) = setup();
    let id = queue(&mut s, "O/A", "one");
    launch(&mut s, id, 2).unwrap();
    for e in [
        Event::AgentStarted,
        Event::PrOpened { number: 5 },
        Event::ChecksStarted,
    ] {
        s.apply(id, e, 2).unwrap();
    }
    fix(&mut s, id, "one", 2).unwrap();
    for e in [
        Event::PrOpened { number: 5 },
        Event::ReviewReady,
        Event::Merged,
    ] {
        s.apply(id, e, 2).unwrap();
        assert_eq!(count(d.path(), "run_locks"), 1);
    }
    let job = s.apply(id, Event::DefaultGreen, 3).unwrap();
    assert_eq!(
        (job.state, job.attempts, job.merged, job.repository.as_str()),
        (State::Done, 1, true, "o/a")
    );
    assert_eq!(count(d.path(), "run_locks"), 0);
    assert_eq!(count(d.path(), "runs"), 1);
    let events = s.events(id).unwrap();
    assert_eq!(events.len(), 10);
    assert_eq!(events[0].from, None);
    assert!(events.windows(2).all(|w| w[1].from == Some(w[0].to)));
    assert_eq!(s.audit().unwrap().len(), 10);
}

#[test]
fn an_illegal_transition_changes_nothing() {
    let (_d, mut s) = setup();
    let id = queue(&mut s, "o/a", "one");
    assert!(matches!(
        s.apply(id, Event::Merged, 2),
        Err(Error::Illegal(_))
    ));
    assert!(matches!(
        s.apply(id, Event::DefaultGreen, 2),
        Err(Error::Illegal(_))
    ));
    assert_eq!(s.job(id).unwrap().state, State::Queued);
    assert_eq!(s.events(id).unwrap().len(), 1);
    assert!(matches!(s.apply(99, Event::Park, 2), Err(Error::NoSuchJob)));
}

#[test]
fn a_failed_write_rolls_the_whole_transition_back() {
    let (d, mut s) = setup();
    let id = queue(&mut s, "o/a", "one");
    raw(d.path())
        .execute_batch(
            "CREATE TRIGGER boom BEFORE INSERT ON audit BEGIN SELECT RAISE(ABORT, 'boom'); END;",
        )
        .unwrap();
    assert!(matches!(launch(&mut s, id, 2), Err(Error::Database(_))));
    let job = s.job(id).unwrap();
    assert_eq!((job.state, job.attempts), (State::Queued, 0));
    assert_eq!(
        (
            count(d.path(), "run_locks"),
            count(d.path(), "runs"),
            count(d.path(), "job_events")
        ),
        (0, 0, 1)
    );
}

#[test]
fn one_per_repository_and_three_in_all() {
    let (d, mut s) = setup();
    let a1 = queue(&mut s, "o/a", "one");
    let a2 = queue(&mut s, "O/A", "two");
    let b = queue(&mut s, "o/b", "one");
    let c = queue(&mut s, "o/c", "one");
    let e = queue(&mut s, "o/d", "one");
    launch(&mut s, a1, 2).unwrap();
    assert!(matches!(launch(&mut s, a2, 2), Err(Error::RepositoryBusy)));
    launch(&mut s, b, 2).unwrap();
    launch(&mut s, c, 2).unwrap();
    assert!(matches!(launch(&mut s, e, 2), Err(Error::TooManyRunning)));
    // The database itself refuses a fourth lock.
    assert!(raw(d.path())
        .execute("INSERT INTO run_locks VALUES ('o/d', ?1, 0)", [e])
        .is_err());
    s.apply(a1, Event::Fail(FailReason::AgentError), 3).unwrap();
    launch(&mut s, e, 4).unwrap();
}

#[test]
fn a_merged_job_blocks_its_repository_until_done_even_without_a_lock() {
    let (d, mut s) = setup();
    let first = queue(&mut s, "o/a", "one");
    let second = queue(&mut s, "o/a", "two");
    to_pr_open(&mut s, first);
    s.apply(first, Event::Park, 3).unwrap();
    assert_eq!(count(d.path(), "run_locks"), 0);
    // The owner merged it while it was parked.
    s.apply(first, Event::Merged, 4).unwrap();
    assert!(matches!(
        launch(&mut s, second, 5),
        Err(Error::RepositoryBusy)
    ));
    s.apply(first, Event::DefaultGreen, 6).unwrap();
    launch(&mut s, second, 7).unwrap();
}

#[test]
fn two_connections_cannot_both_take_a_lock() {
    for round in 0..10 {
        let (d, mut s) = setup();
        // Even rounds race for one repository, odd rounds for the third and last slot.
        let ids = if round % 2 == 0 {
            [queue(&mut s, "o/a", "one"), queue(&mut s, "o/a", "two")]
        } else {
            for repo in ["o/a", "o/b"] {
                let id = queue(&mut s, repo, "running");
                launch(&mut s, id, 2).unwrap();
            }
            [queue(&mut s, "o/c", "one"), queue(&mut s, "o/d", "one")]
        };
        let barrier = Arc::new(Barrier::new(2));
        let threads: Vec<_> = ids
            .into_iter()
            .map(|id| {
                let mut store = Store::open(d.path()).unwrap();
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    launch(&mut store, id, 3)
                })
            })
            .collect();
        let results: Vec<_> = threads.into_iter().map(|t| t.join().unwrap()).collect();
        assert_eq!(
            results.iter().filter(|r| r.is_ok()).count(),
            1,
            "{results:?}"
        );
        assert!(
            results
                .iter()
                .any(|r| matches!(r, Err(Error::RepositoryBusy | Error::TooManyRunning))),
            "{results:?}"
        );
    }
}

#[test]
fn two_processes_can_create_the_database_at_once() {
    let d = tempfile::tempdir().unwrap();
    enable(d.path(), REPOS);
    let threads: Vec<_> = (0..4)
        .map(|_| {
            let dir = d.path().to_path_buf();
            std::thread::spawn(move || Store::open(&dir).map(|_| ()))
        })
        .collect();
    for t in threads {
        t.join().unwrap().unwrap();
    }
    assert_eq!(
        fs::read_dir(d.path()).unwrap().count(),
        2,
        "only the settings and the database are left"
    );
}

#[test]
fn a_stale_attempt_is_failed_only_when_its_process_is_gone() {
    let (d, mut s) = setup();
    let building = queue(&mut s, "o/a", "one");
    let waiting = queue(&mut s, "o/b", "one");
    launch(&mut s, building, 10).unwrap();
    to_pr_open(&mut s, waiting);
    drop(s);
    let mut s = Store::open(d.path()).unwrap();
    assert!(matches!(s.heartbeat(building, 11), Err(Error::NotHolder)));
    // Not old enough.
    assert_eq!(
        s.recover_stale(10, 100, |_| true).unwrap(),
        Vec::<i64>::new()
    );
    // Old, but still running.
    assert_eq!(
        s.recover_stale(50, 100, |_| false).unwrap(),
        Vec::<i64>::new()
    );
    assert_eq!(count(d.path(), "run_locks"), 2);
    let mut asked = Vec::new();
    let recovered = s.recover_stale(50, 100, |r| {
        asked.push((r.job_id, r.pid));
        true
    });
    assert_eq!(recovered.unwrap(), vec![building]);
    assert_eq!(asked, vec![(building, std::process::id())]);
    assert_eq!(s.job(building).unwrap().state, State::Failed);
    assert_eq!(
        s.events(building)
            .unwrap()
            .last()
            .unwrap()
            .reason
            .as_deref(),
        Some("runner stopped")
    );
    assert_eq!(s.job(waiting).unwrap().state, State::PrOpen);
    assert_eq!(count(d.path(), "run_locks"), 1);
    // One more attempt, then only the owner can queue it.
    s.apply(building, Event::Requeue, 101).unwrap();
    launch(&mut s, building, 102).unwrap();
    s.heartbeat(building, 103).unwrap();
    s.apply(building, Event::Fail(FailReason::AgentError), 104)
        .unwrap();
    assert!(matches!(
        s.apply(building, Event::Requeue, 105),
        Err(Error::Illegal(_))
    ));
    s.apply(
        building,
        Event::NeedsDecision(DecisionReason::RepeatedFailure),
        106,
    )
    .unwrap();
}

#[test]
fn a_heartbeat_keeps_an_attempt() {
    let (_d, mut s) = setup();
    let id = queue(&mut s, "o/a", "one");
    launch(&mut s, id, 10).unwrap();
    s.heartbeat(id, 90).unwrap();
    assert!(s.recover_stale(50, 100, |_| true).unwrap().is_empty());
}

#[test]
fn an_approval_from_before_the_whole_row_was_shown_starts_nothing() {
    let (d, mut s) = setup();
    let id = s.approve(&approval("o/a", "one"), 1).unwrap();
    // The latest approval counts. This is the hash that was stored for the file and the text alone.
    let old = "133bc9b03360474779a233a8fe4ba52f61084837c3b0d858ab60a43b6de120c8";
    raw(d.path())
        .execute(
            "INSERT INTO approvals (job_id, tracker_file, item_sha256, prompt_sha256, approved_at)
             SELECT job_id, tracker_file, ?1, prompt_sha256, 2 FROM approvals",
            [old],
        )
        .unwrap();
    assert!(!s
        .approval_matches(id, "ROADMAP.md", "one", b"prompt")
        .unwrap());
    assert!(matches!(
        s.launch(id, "ROADMAP.md", "one", b"prompt", 2),
        Err(Error::ApprovalChanged)
    ));
    // Its row has a job, so it is not queued beside it, but it can be approved again.
    assert!(matches!(
        s.approve(&approval("o/a", "one"), 3),
        Err(Error::Duplicate)
    ));
    s.reapprove(id, &approval("o/a", "one"), 3).unwrap();
    s.launch(id, "ROADMAP.md", "one", b"prompt", 4).unwrap();
}

#[test]
fn approval_stores_hashes_not_text() {
    let (d, mut s) = setup();
    let id = s
        .approve(
            &Approval {
                prompt: b"PROMPT-CONTENTS",
                ..approval("o/a", "SECRET-ITEM-TEXT")
            },
            1,
        )
        .unwrap();
    assert!(matches!(
        s.approve(&approval("o/a", "SECRET-ITEM-TEXT"), 2),
        Err(Error::Duplicate)
    ));
    assert!(s
        .approval_matches(id, "ROADMAP.md", "SECRET-ITEM-TEXT", b"PROMPT-CONTENTS")
        .unwrap());
    assert!(!s
        .approval_matches(id, "ROADMAP.md", "edited", b"PROMPT-CONTENTS")
        .unwrap());
    assert!(!s
        .approval_matches(id, "OTHER.md", "SECRET-ITEM-TEXT", b"PROMPT-CONTENTS")
        .unwrap());
    assert!(!s
        .approval_matches(id, "ROADMAP.md", "SECRET-ITEM-TEXT", b"changed")
        .unwrap());
    drop(s);
    let bytes = fs::read(database_file(d.path())).unwrap();
    for secret in [&b"SECRET-ITEM-TEXT"[..], b"PROMPT-CONTENTS"] {
        assert!(!bytes.windows(secret.len()).any(|w| w == secret));
    }
}

#[test]
fn approval_input_is_checked() {
    let (_d, mut s) = setup();
    for bad in [
        approval("nope", "x"),
        approval("o/a", "  "),
        Approval {
            item_id: "a\nb",
            ..approval("o/a", "x")
        },
        Approval {
            tracker_file: "../x.md",
            ..approval("o/a", "x")
        },
        Approval {
            tracker_file: "/etc/passwd",
            ..approval("o/a", "x")
        },
    ] {
        assert!(matches!(s.approve(&bad, 1), Err(Error::Invalid(_))));
    }
    assert!(s.jobs().unwrap().is_empty());
}

#[test]
fn history_is_append_only() {
    let (d, mut s) = setup();
    queue(&mut s, "o/a", "one");
    let db = raw(d.path());
    db.execute_batch("PRAGMA recursive_triggers=OFF;").unwrap();
    for table in ["audit", "job_events", "approvals"] {
        assert!(
            db.execute(&format!("DELETE FROM {table}"), []).is_err(),
            "{table}"
        );
        assert!(
            db.execute(&format!("UPDATE {table} SET id = id"), [])
                .is_err(),
            "{table}"
        );
        assert!(
            db.execute(
                &format!("INSERT OR REPLACE INTO {table} SELECT * FROM {table}"),
                []
            )
            .is_err(),
            "{table}"
        );
    }
}

#[test]
fn a_damaged_or_altered_database_is_refused() {
    let refused = |dir: &Path| {
        let before = fs::read(database_file(dir)).unwrap();
        assert!(Store::open(dir).is_err());
        assert!(Store::open_read_only(dir).is_err());
        assert_eq!(
            fs::read(database_file(dir)).unwrap(),
            before,
            "a refused database is left as it is"
        );
    };

    let (d, s) = setup();
    drop(s);
    fs::write(
        database_file(d.path()),
        b"this is not a database, not at all, not even close to one",
    )
    .unwrap();
    refused(d.path());

    // Cut off half way.
    let (d, mut s) = setup();
    queue(&mut s, "o/a", "one");
    drop(s);
    let bytes = fs::read(database_file(d.path())).unwrap();
    fs::write(database_file(d.path()), &bytes[..bytes.len() / 2]).unwrap();
    refused(d.path());

    for damage in [
        "DROP TRIGGER audit_no_delete;",
        "DROP TABLE usage;",
        "CREATE TRIGGER quiet BEFORE INSERT ON audit BEGIN SELECT RAISE(IGNORE); END;",
        "CREATE TRIGGER unlock AFTER INSERT ON run_locks BEGIN DELETE FROM run_locks; END;",
        "CREATE VIEW extra AS SELECT 1;",
        "PRAGMA user_version=99;",
        "PRAGMA application_id=1;",
    ] {
        let (d, s) = setup();
        drop(s);
        raw(d.path()).execute_batch(damage).unwrap();
        refused(d.path());
    }

    // Emptied: its locks and audit log are gone, so it is not taken for a new one.
    let (d, s) = setup();
    drop(s);
    fs::write(database_file(d.path()), b"").unwrap();
    refused(d.path());

    // Somebody else's database.
    let d = tempfile::tempdir().unwrap();
    enable(d.path(), REPOS);
    raw(d.path())
        .execute_batch("CREATE TABLE theirs (x);")
        .unwrap();
    refused(d.path());
}

#[test]
fn reopening_keeps_the_schema_version_and_the_jobs() {
    let (d, mut s) = setup();
    let id = queue(&mut s, "o/a", "one");
    drop(s);
    let version: i64 = raw(d.path())
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(version, 7);
    assert_eq!(
        Store::open(d.path()).unwrap().job(id).unwrap().state,
        State::Queued
    );
    assert_eq!(
        Store::open_read_only(d.path())
            .unwrap()
            .unwrap()
            .jobs()
            .unwrap()
            .len(),
        1
    );
}

const CRASH_DIR: &str = "PROJECT_RUNNER_CRASH_DIR";

/// Run by `a_crash_keeps_what_was_committed_and_nothing_else` in a child process; does nothing otherwise.
#[test]
fn crash_child() {
    let Ok(dir) = std::env::var(CRASH_DIR) else {
        return;
    };
    let dir = Path::new(&dir);
    let mut s = Store::open(dir).unwrap();
    let id = queue(&mut s, "o/a", "one");
    launch(&mut s, id, 10).unwrap();
    let db = raw(dir);
    // A cache this small makes SQLite write pages into the file before the commit, leaving a journal to roll back.
    db.execute_batch("PRAGMA cache_size=1; BEGIN IMMEDIATE; UPDATE jobs SET state='done'; DELETE FROM run_locks;").unwrap();
    for _ in 0..200 {
        db.execute("INSERT INTO job_events (job_id, at, event, to_state, reason) VALUES (?1, 0, 'x', 'done', ?2)", (id, "y".repeat(500)))
            .unwrap();
    }
    std::process::abort();
}

#[test]
fn a_crash_keeps_what_was_committed_and_nothing_else() {
    let d = tempfile::tempdir().unwrap();
    enable(d.path(), REPOS);
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "crash_child"])
        .env(CRASH_DIR, d.path())
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(
        d.path().join("runner.db-journal").exists(),
        "the child did not crash inside its transaction"
    );
    let mut s = Store::open_read_only(d.path()).unwrap().unwrap();
    let jobs = s.jobs().unwrap();
    assert_eq!(jobs[0].state, State::Launching);
    assert_eq!(s.events(jobs[0].id).unwrap().len(), 2);
    assert_eq!(count(d.path(), "run_locks"), 1);
    assert!(s.heartbeat(jobs[0].id, 11).is_err());
    let mut s = Store::open(d.path()).unwrap();
    assert_eq!(
        s.recover_stale(50, 100, |_| true).unwrap(),
        vec![jobs[0].id]
    );
    assert_eq!(count(d.path(), "run_locks"), 0);
}

#[cfg(unix)]
#[test]
fn the_database_is_owner_only_and_never_a_link() {
    use std::os::unix::fs::PermissionsExt;
    let (d, s) = setup();
    drop(s);
    let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&database_file(d.path())), 0o600);
    fs::set_permissions(database_file(d.path()), fs::Permissions::from_mode(0o644)).unwrap();
    drop(Store::open(d.path()).unwrap());
    assert_eq!(mode(&database_file(d.path())), 0o600);

    let elsewhere = d.path().join("elsewhere");
    fs::rename(database_file(d.path()), &elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, database_file(d.path())).unwrap();
    assert!(matches!(Store::open(d.path()), Err(Error::Refused(_))));
    assert!(matches!(
        Store::open_read_only(d.path()),
        Err(Error::Refused(_))
    ));
}

#[test]
fn a_red_default_branch_blocks_the_repository_until_green() {
    let (d, mut s) = setup();
    let first = queue(&mut s, "o/a", "one");
    let second = queue(&mut s, "o/a", "two");
    to_pr_open(&mut s, first);
    s.apply(first, Event::Merged, 3).unwrap();
    s.apply(first, Event::DefaultRed, 4).unwrap();
    assert_eq!(s.job(first).unwrap().state, State::NeedsDecision);
    assert_eq!(count(d.path(), "run_locks"), 0);
    assert!(matches!(
        launch(&mut s, second, 5),
        Err(Error::RepositoryBusy)
    ));
    s.apply(first, Event::DefaultGreen, 6).unwrap();
    launch(&mut s, second, 7).unwrap();
}

#[test]
fn a_launch_needs_the_approved_row_and_prompt() {
    let (d, mut s) = setup();
    let id = queue(&mut s, "o/a", "one");
    for (file, text, prompt) in [
        ("ROADMAP.md", "edited", &b"prompt"[..]),
        ("ROADMAP.md", "one", b"changed"),
        ("OTHER.md", "one", b"prompt"),
    ] {
        assert!(matches!(
            s.launch(id, file, text, prompt, 2),
            Err(Error::ApprovalChanged)
        ));
    }
    assert!(matches!(
        s.apply(id, Event::Launch, 2),
        Err(Error::ApprovalNotChecked)
    ));
    assert_eq!(s.job(id).unwrap().state, State::Queued);
    assert_eq!(count(d.path(), "run_locks"), 0);
}

#[test]
fn a_waiting_job_can_be_approved_again() {
    let (d, mut s) = setup();
    let id = queue(&mut s, "o/a", "one");
    let other = queue(&mut s, "o/a", "two");
    let newer = Approval {
        item_id: "i7",
        prompt: b"new prompt",
        ..approval("o/a", "one, edited")
    };
    assert!(matches!(
        s.reapprove(other, &approval("o/a", "one"), 2),
        Err(Error::Duplicate)
    ));
    assert!(matches!(
        s.reapprove(id, &approval("o/b", "one"), 2),
        Err(Error::CannotReapprove)
    ));
    s.reapprove(id, &newer, 2).unwrap();
    assert_eq!(s.jobs().unwrap().len(), 2);
    assert_eq!(s.job(id).unwrap().item_id, "i7");
    assert_eq!(count(d.path(), "approvals"), 3);
    assert_eq!(s.audit().unwrap().last().unwrap().action, "reapprove");
    assert!(matches!(launch(&mut s, id, 3), Err(Error::ApprovalChanged)));
    s.launch(id, "ROADMAP.md", "one, edited", b"new prompt", 3)
        .unwrap();
    assert!(matches!(
        s.reapprove(id, &newer, 4),
        Err(Error::CannotReapprove)
    ));
    // The replaced row text is free again.
    queue(&mut s, "o/a", "one");
}

#[test]
fn a_replaced_runner_cannot_change_the_newer_attempt() {
    let (d, mut old) = setup();
    let id = queue(&mut old, "o/a", "one");
    launch(&mut old, id, 10).unwrap();
    let mut new = Store::open(d.path()).unwrap();
    new.recover_stale(50, 100, |_| true).unwrap();
    new.apply(id, Event::Requeue, 101).unwrap();
    launch(&mut new, id, 102).unwrap();
    for event in [
        Event::AgentStarted,
        Event::Fail(FailReason::AgentError),
        Event::Fail(FailReason::SetupError),
    ] {
        assert!(matches!(old.apply(id, event, 103), Err(Error::NotHolder)));
    }
    new.apply(id, Event::AgentStarted, 104).unwrap();
    assert!(matches!(
        old.apply(id, Event::PrOpened { number: 5 }, 105),
        Err(Error::NotHolder)
    ));
    // What the owner or GitHub says is accepted from any process.
    old.apply(id, Event::Park, 106).unwrap();
}

#[test]
fn another_spelling_of_the_same_row_is_the_same_item() {
    let (_d, mut s) = setup();
    let row = |file, text| Approval {
        tracker_file: file,
        ..approval("o/a", text)
    };
    let id = s.approve(&row("d/R.md", "one"), 1).unwrap();
    assert!(matches!(
        s.approve(&row("d\\R.md", " one \n"), 1),
        Err(Error::Duplicate)
    ));
    assert!(s
        .approval_matches(id, "d\\R.md", "one ", b"prompt")
        .unwrap());
    for file in ["d//R.md", "d/./R.md", "./d/R.md", "d/R.md/", "d\\..\\R.md"] {
        assert!(
            matches!(s.approve(&row(file, "one"), 1), Err(Error::Invalid(_))),
            "{file}"
        );
    }
    assert!(matches!(
        s.approve(
            &Approval {
                item_id: "i\u{202e}1",
                ..approval("o/a", "x")
            },
            1
        ),
        Err(Error::Invalid(_))
    ));
}

#[test]
fn unknown_stored_values_are_named_and_do_not_stop_recovery() {
    let (d, mut s) = setup();
    let bad = queue(&mut s, "o/a", "one");
    let good = queue(&mut s, "o/b", "one");
    launch(&mut s, bad, 10).unwrap();
    launch(&mut s, good, 10).unwrap();
    let db = raw(d.path());
    db.execute("UPDATE runs SET holder = 'x' WHERE job_id = ?1", [bad])
        .unwrap();
    assert_eq!(s.recover_stale(50, 100, |_| true).unwrap(), vec![good]);
    assert_eq!(s.running().unwrap(), 1);
    db.execute_batch("PRAGMA ignore_check_constraints=ON; UPDATE jobs SET state = 'odd';")
        .unwrap();
    assert!(matches!(s.jobs(), Err(Error::Refused(_))));
}

#[test]
fn a_replaced_runner_cannot_release_the_newer_attempts_lock() {
    let (d, mut old) = setup();
    let id = queue(&mut old, "o/a", "one");
    launch(&mut old, id, 10).unwrap();
    let mut new = Store::open(d.path()).unwrap();
    new.recover_stale(50, 100, |_| true).unwrap();
    new.apply(id, Event::Requeue, 101).unwrap();
    launch(&mut new, id, 102).unwrap();
    let limit = Event::NeedsDecision(DecisionReason::LimitHit);
    let refused = |old: &mut Store| {
        for event in [limit, Event::Fail(FailReason::ChecksFailed)] {
            assert!(matches!(old.apply(id, event, 103), Err(Error::NotHolder)));
        }
        assert!(matches!(fix(old, id, "one", 103), Err(Error::NotHolder)));
        assert_eq!(count(d.path(), "run_locks"), 1);
    };
    refused(&mut old);
    // Still refused once the newer attempt only waits on GitHub.
    new.apply(id, Event::AgentStarted, 104).unwrap();
    new.apply(id, Event::PrOpened { number: 5 }, 105).unwrap();
    new.apply(id, Event::ChecksStarted, 106).unwrap();
    refused(&mut old);
    assert_eq!(state_of(&new, id), State::ChecksRunning);
    new.apply(id, limit, 107).unwrap();
}

fn state_of(s: &Store, id: i64) -> State {
    s.job(id).unwrap().state
}

#[test]
fn a_restarted_runner_can_judge_a_job_that_waits_on_github() {
    let (d, mut old) = setup();
    let id = queue(&mut old, "o/a", "one");
    to_pr_open(&mut old, id);
    drop(old);
    let mut new = Store::open(d.path()).unwrap();
    new.apply(id, Event::NeedsDecision(DecisionReason::LimitHit), 3)
        .unwrap();
}

#[test]
fn a_restarted_runner_records_the_pull_request_opened_before_the_crash() {
    let (d, mut old) = setup();
    let id = queue(&mut old, "o/a", "one");
    launch(&mut old, id, 10).unwrap();
    old.apply(id, Event::AgentStarted, 11).unwrap();
    drop(old);
    let mut new = Store::open(d.path()).unwrap();
    assert!(matches!(
        new.apply(id, Event::PrFound { number: 5 }, 100),
        Err(Error::NotHolder)
    ));
    assert!(matches!(
        new.recover_pr(id, 5, 100, |_| false),
        Err(Error::NotHolder)
    ));
    let job = new
        .recover_pr(id, 5, 100, |r| r.pid == std::process::id())
        .unwrap();
    assert_eq!(
        (job.state, job.pr.map(|p| p.number)),
        (State::PrOpen, Some(5))
    );
    assert_eq!(count(d.path(), "run_locks"), 1);
    assert_eq!(
        new.audit().unwrap().last().unwrap().action,
        "pull request found"
    );
    assert!(new.recover_stale(500, 600, |_| true).unwrap().is_empty());
}

#[test]
fn a_pull_request_found_after_the_attempt_failed_is_still_followed() {
    let (d, mut old) = setup();
    let id = queue(&mut old, "o/a", "one");
    launch(&mut old, id, 10).unwrap();
    old.apply(id, Event::AgentStarted, 11).unwrap();
    drop(old);
    let mut new = Store::open(d.path()).unwrap();
    new.recover_stale(50, 100, |_| true).unwrap();
    let job = new
        .recover_pr(id, 5, 101, |_| panic!("no turn is open"))
        .unwrap();
    assert_eq!(
        (job.state, job.pr.map(|p| p.number)),
        (State::Failed, Some(5))
    );
    assert_eq!(count(d.path(), "run_locks"), 0);
    new.apply(id, Event::Merged, 102).unwrap();
    assert_eq!(state_of(&new, id), State::Merged);
}

#[test]
fn a_pull_request_is_not_recovered_from_under_a_turn_that_moved() {
    let (d, mut old) = setup();
    let id = queue(&mut old, "o/a", "one");
    launch(&mut old, id, 10).unwrap();
    old.apply(id, Event::AgentStarted, 11).unwrap();
    let mut new = Store::open(d.path()).unwrap();
    let got = new.recover_pr(id, 5, 100, |_| {
        old.heartbeat(id, 99).unwrap();
        true
    });
    assert!(matches!(got, Err(Error::NotHolder)));
    assert_eq!(state_of(&old, id), State::Building);
}

#[test]
fn a_fix_turn_needs_the_approved_row_and_prompt() {
    let (d, mut s) = setup();
    let id = queue(&mut s, "o/a", "one");
    to_pr_open(&mut s, id);
    s.apply(id, Event::ChecksStarted, 3).unwrap();
    for (file, text, prompt) in [
        ("ROADMAP.md", "edited", &b"prompt"[..]),
        ("ROADMAP.md", "one", b"changed"),
        ("OTHER.md", "one", b"prompt"),
    ] {
        assert!(matches!(
            s.request_fix(id, file, text, prompt, 4),
            Err(Error::ApprovalChanged)
        ));
    }
    assert!(matches!(
        s.apply(id, Event::FixRequested, 4),
        Err(Error::ApprovalNotChecked)
    ));
    assert_eq!(state_of(&s, id), State::ChecksRunning);
    enable(d.path(), &["o/b"]);
    assert!(matches!(fix(&mut s, id, "one", 4), Err(Error::NotEnabled)));
    enable(d.path(), REPOS);
    assert_eq!(fix(&mut s, id, "one", 5).unwrap().state, State::Building);
}

#[test]
fn an_idle_older_runner_cannot_judge_a_job_a_newer_one_took_over() {
    let limit = Event::NeedsDecision(DecisionReason::LimitHit);
    for takeover in ["fix turn", "new attempt"] {
        let (d, mut first) = setup();
        let id = queue(&mut first, "o/a", "one");
        to_pr_open(&mut first, id);
        first.apply(id, Event::ChecksStarted, 3).unwrap();
        // Opened now, but it never starts a turn for the job.
        let mut idle = Store::open(d.path()).unwrap();
        let mut new = Store::open(d.path()).unwrap();
        if takeover == "fix turn" {
            fix(&mut new, id, "one", 4).unwrap();
        } else {
            new.apply(id, Event::Park, 4).unwrap();
            new.apply(id, Event::Requeue, 5).unwrap();
            launch(&mut new, id, 6).unwrap();
            new.apply(id, Event::AgentStarted, 7).unwrap();
        }
        new.apply(id, Event::PrOpened { number: 5 }, 8).unwrap();
        new.apply(id, Event::ChecksStarted, 9).unwrap();
        for event in [limit, Event::Fail(FailReason::ChecksFailed)] {
            let got = idle.apply(id, event, 10);
            assert!(matches!(got, Err(Error::NotHolder)), "{takeover}");
        }
        let got = fix(&mut idle, id, "one", 10);
        assert!(matches!(got, Err(Error::NotHolder)), "{takeover}");
        assert_eq!(count(d.path(), "run_locks"), 1);
        assert_eq!(state_of(&new, id), State::ChecksRunning);
    }
}

fn turn(input: u64, output: u64, cache_creation: u64, cache_read: u64) -> Tokens {
    Tokens {
        input,
        output,
        cache_creation,
        cache_read,
    }
}

/// A usage row for the job's latest run, as a supervised turn leaves it.
fn spend(data_dir: &Path, job_id: i64, t: Tokens) {
    raw(data_dir)
        .execute(
            "INSERT INTO usage (run_id, input_tokens, output_tokens, cache_creation_tokens, cache_read_tokens, updated_at)
             SELECT id, ?2, ?3, ?4, ?5, 0 FROM runs WHERE job_id = ?1 ORDER BY attempt DESC LIMIT 1
             ON CONFLICT (run_id) DO UPDATE SET
               input_tokens = input_tokens + ?2, output_tokens = output_tokens + ?3,
               cache_creation_tokens = cache_creation_tokens + ?4, cache_read_tokens = cache_read_tokens + ?5",
            [job_id, t.input as i64, t.output as i64, t.cache_creation as i64, t.cache_read as i64],
        )
        .unwrap();
}

#[test]
fn usage_adds_up_over_turns_and_attempts() {
    let (d, mut s) = setup();
    let id = queue(&mut s, "o/a", "one");
    assert!(s.usage().unwrap().is_empty());

    // Launching at 100, the pull request at 190: 90 seconds of agent time.
    launch(&mut s, id, 100).unwrap();
    s.apply(id, Event::AgentStarted, 110).unwrap();
    // A turn that has reported nothing yet is not a zero.
    spend(d.path(), id, turn(0, 0, 0, 0));
    assert!(s.usage().unwrap().is_empty());
    spend(d.path(), id, turn(10, 20, 30, 1000));
    s.apply(id, Event::PrOpened { number: 5 }, 190).unwrap();
    // Waiting for checks and review is not agent time; a fix turn is.
    s.apply(id, Event::ChecksStarted, 200).unwrap();
    fix(&mut s, id, "one", 1000).unwrap();
    spend(d.path(), id, turn(1, 2, 3, 4));
    // An attempt that failed still spent what it spent.
    s.apply(id, Event::Fail(FailReason::ChecksFailed), 1030)
        .unwrap();

    let u = s.usage().unwrap();
    assert_eq!(u.len(), 1);
    assert_eq!(
        (u[0].job_id, u[0].tokens, u[0].cache_read, u[0].seconds),
        (id, Some(66), Some(1004), Some(120))
    );
}

#[test]
fn the_ledger_export_is_read_back_by_project_core() {
    let (d, mut s) = setup();
    let id = queue(&mut s, "o/a", "one");
    let waiting = queue(&mut s, "o/b", "two");
    let read = |repo: &str| {
        project_core::runner_ledger::read(d.path(), repo)
            .unwrap()
            .unwrap()
    };
    // written as soon as a job is approved
    let l = read("o/b");
    assert_eq!((l.rows.len(), l.rows[0].status.as_str()), (1, "queued"));
    assert_eq!((l.rows[0].tokens, l.rows[0].minutes), (None, None));

    launch(&mut s, id, 100).unwrap();
    assert_eq!(read("o/a").status.as_deref(), Some("running"));
    s.apply(id, Event::AgentStarted, 100).unwrap();
    spend(d.path(), id, turn(1000, 200, 300, 9999));
    s.apply(id, Event::PrOpened { number: 5 }, 250).unwrap();

    let l = read("o/a");
    let r = &l.rows[0];
    assert_eq!(
        (r.item.as_str(), r.status.as_str(), r.pr),
        ("i1", "inReview", Some(5))
    );
    assert_eq!((r.tokens, r.minutes, r.cost), (Some(1500), Some(2.5), None));
    assert_eq!(r.note, format!("job {id}"));
    s.apply(id, Event::Merged, 300).unwrap();
    s.apply(id, Event::DefaultGreen, 300).unwrap();
    assert_eq!(read("o/a").status.as_deref(), Some("finished"));
    assert_eq!(read("o/a").rows[0].status, "merged");

    // one file per repository, and rewriting them gives the same
    let files = project_runner::ledger_export::write(&s, d.path()).unwrap();
    assert_eq!(files.len(), 2);
    let text = fs::read_to_string(&files[0]).unwrap();
    assert!(!text.contains("one") && !text.contains('$'), "{text}");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&files[0]).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    s.apply(waiting, Event::Park, 301).unwrap();
    assert_eq!(read("o/b").rows[0].status, "parked");
    // nothing is left behind by the replace
    assert_eq!(
        fs::read_dir(project_core::runner_ledger::ledger_dir(d.path()))
            .unwrap()
            .count(),
        2
    );
}

#[test]
fn a_recovered_attempt_counts_agent_time_only_to_its_last_heartbeat() {
    let (_d, mut s) = setup();
    let id = queue(&mut s, "o/a", "one");
    launch(&mut s, id, 100).unwrap();
    s.apply(id, Event::AgentStarted, 100).unwrap();
    s.heartbeat(id, 160).unwrap();
    // noticed a day later
    assert_eq!(s.recover_stale(1000, 90_000, |_| true).unwrap(), [id]);
    assert_eq!(s.usage().unwrap()[0].seconds, Some(60));
}

#[test]
fn a_job_approved_by_a_name_with_its_value_is_known_after_its_row_changed() {
    let (_d, mut s) = setup();
    let was = Approval {
        name: "Sell bread — high",
        ..approval("o/a", "| Sell bread | high | dry | todo |")
    };
    s.approve(&was, 1).unwrap();
    let now = Approval {
        name: "Sell bread",
        short_text: "Sell bread — high",
        ..approval("o/a", "| Sell bread | high | fresh | todo |")
    };
    assert!(matches!(s.approve(&now, 2), Err(Error::Duplicate)));
}
