use project_runner::settings::{settings_file, Off};
use project_runner::state::{DecisionReason, Event, FailReason, State};
use project_runner::store::{database_file, Approval, Error, Store};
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
        item_text: text,
        prompt: b"prompt",
    }
}

fn queue(s: &mut Store, repo: &str, text: &str) -> i64 {
    s.approve(&approval(repo, text), 1).unwrap()
}

fn to_pr_open(s: &mut Store, id: i64) {
    for e in [
        Event::Launch,
        Event::AgentStarted,
        Event::PrOpened { number: 5 },
    ] {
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
    assert!(matches!(
        s.apply(id, Event::Launch, 2),
        Err(Error::NotEnabled)
    ));
    assert!(matches!(
        s.approve(&approval("o/a", "two"), 2),
        Err(Error::NotEnabled)
    ));
    fs::remove_file(settings_file(d.path())).unwrap();
    assert!(matches!(
        s.apply(id, Event::Launch, 2),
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
    for e in [
        Event::Launch,
        Event::AgentStarted,
        Event::PrOpened { number: 5 },
        Event::ChecksStarted,
        Event::FixRequested,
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
    assert!(matches!(
        s.apply(id, Event::Launch, 2),
        Err(Error::Database(_))
    ));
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
    s.apply(a1, Event::Launch, 2).unwrap();
    assert!(matches!(
        s.apply(a2, Event::Launch, 2),
        Err(Error::RepositoryBusy)
    ));
    s.apply(b, Event::Launch, 2).unwrap();
    s.apply(c, Event::Launch, 2).unwrap();
    assert!(matches!(
        s.apply(e, Event::Launch, 2),
        Err(Error::TooManyRunning)
    ));
    // The database itself refuses a fourth lock.
    assert!(raw(d.path())
        .execute("INSERT INTO run_locks VALUES ('o/d', ?1, 0)", [e])
        .is_err());
    s.apply(a1, Event::Fail(FailReason::AgentError), 3).unwrap();
    s.apply(e, Event::Launch, 4).unwrap();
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
        s.apply(second, Event::Launch, 5),
        Err(Error::RepositoryBusy)
    ));
    s.apply(first, Event::DefaultGreen, 6).unwrap();
    s.apply(second, Event::Launch, 7).unwrap();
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
                s.apply(id, Event::Launch, 2).unwrap();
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
                    store.apply(id, Event::Launch, 3)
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
}

#[test]
fn a_stale_attempt_is_failed_only_when_its_process_is_gone() {
    let (d, mut s) = setup();
    let building = queue(&mut s, "o/a", "one");
    let waiting = queue(&mut s, "o/b", "one");
    s.apply(building, Event::Launch, 10).unwrap();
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
    s.apply(building, Event::Launch, 102).unwrap();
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
    s.apply(id, Event::Launch, 10).unwrap();
    s.heartbeat(id, 90).unwrap();
    assert!(s.recover_stale(50, 100, |_| true).unwrap().is_empty());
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
        let key = if table == "approvals" { "job_id" } else { "id" };
        assert!(
            db.execute(&format!("DELETE FROM {table}"), []).is_err(),
            "{table}"
        );
        assert!(
            db.execute(&format!("UPDATE {table} SET {key} = {key}"), [])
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
        "PRAGMA user_version=99;",
        "PRAGMA application_id=1;",
    ] {
        let (d, s) = setup();
        drop(s);
        raw(d.path()).execute_batch(damage).unwrap();
        refused(d.path());
    }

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
    assert_eq!(version, 1);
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
    s.apply(id, Event::Launch, 10).unwrap();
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
