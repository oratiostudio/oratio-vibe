//! The binary, with the data folder override that only debug builds honour.
#![cfg(debug_assertions)]

use project_runner::state::Event;
use project_runner::store::{Approval, Store};
use runner_link::{Reply, Request};
use std::fs;
use std::path::Path;
use std::process::{Command, Output};
use std::time::Duration;

fn run(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_project-runner"))
        .args(args)
        .env("PROJECT_EXPLORER_DATA", dir)
        .output()
        .unwrap()
}

fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

#[test]
fn off_by_default_and_creates_nothing() {
    let d = tempfile::tempdir().unwrap();
    for args in [["status"], ["jobs"]] {
        let o = run(d.path(), &args);
        assert!(o.status.success());
        assert!(out(&o).starts_with("The runner is off"));
    }
    assert_eq!(fs::read_dir(d.path()).unwrap().count(), 0);
}

#[test]
fn on_without_a_database_still_creates_nothing() {
    let d = tempfile::tempdir().unwrap();
    fs::write(
        d.path().join("runner.json"),
        r#"{"enabled":true,"repositories":["o/a"]}"#,
    )
    .unwrap();
    assert!(out(&run(d.path(), &["status"])).contains("Jobs: 0 (0 running)"));
    assert!(out(&run(d.path(), &["jobs"])).contains("No jobs."));
    assert!(!d.path().join("runner.db").exists());

    fs::write(
        d.path().join("runner.db"),
        b"garbage garbage garbage garbage garbage",
    )
    .unwrap();
    assert!(!run(d.path(), &["status"]).status.success());
}

#[test]
fn counts_locks_and_hides_characters_that_steer_a_terminal() {
    let d = tempfile::tempdir().unwrap();
    fs::write(
        d.path().join("runner.json"),
        r#"{"enabled":true,"repositories":["o/a"]}"#,
    )
    .unwrap();
    let mut s = Store::open(d.path()).unwrap();
    let id = s
        .approve(
            &Approval {
                repository: "o/a",
                item_id: "i1",
                tracker_file: "ROADMAP.md",
                name: "one",
                short_text: "one",
                item_text: "one",
                others: &[],
                prompt: b"p",
            },
            1,
        )
        .unwrap();
    s.launch(id, "ROADMAP.md", "one", b"p", 2).unwrap();
    for e in [Event::AgentStarted, Event::PrOpened { number: 5 }] {
        s.apply(id, e, 3).unwrap();
    }
    s.apply(id, Event::Park, 4).unwrap();
    // Merged while parked: a running state without a lock.
    s.apply(id, Event::Merged, 5).unwrap();
    assert!(out(&run(d.path(), &["status"])).contains("Jobs: 1 (0 running)"));
    rusqlite::Connection::open(d.path().join("runner.db"))
        .unwrap()
        .execute("UPDATE jobs SET item_id = ?1", ["a\u{202e}\tb"])
        .unwrap();
    assert!(out(&run(d.path(), &["jobs"])).contains("\ta??b #5"));
}

#[test]
fn serve_refuses_while_the_runner_is_off() {
    let d = tempfile::tempdir().unwrap();
    let o = run(d.path(), &["serve"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&o.stderr).contains("The runner is off"));
    assert_eq!(fs::read_dir(d.path()).unwrap().count(), 0);
}

const READY: &str = r#"{"enabled":true,"repositories":["o/a"],"run":{"commit_name":"R","commit_email":"r@example.invalid","not_contained":true}}"#;

#[test]
fn run_does_nothing_until_it_is_set_up() {
    let d = tempfile::tempdir().unwrap();
    let refused = |why: &str| {
        let o = run(d.path(), &["run"]);
        assert_eq!(o.status.code(), Some(1));
        let said = String::from_utf8_lossy(&o.stderr).into_owned();
        assert!(said.contains(why), "{said}");
    };
    refused("The runner is off");
    let file = d.path().join("runner.json");
    fs::write(&file, r#"{"enabled":true,"repositories":["o/a"]}"#).unwrap();
    refused("`run` part");
    assert!(out(&run(d.path(), &["status"])).contains("cannot start"));
    fs::write(&file, READY.replace("true}}", "false}}")).unwrap();
    refused("`not_contained`");
    assert_eq!(fs::read_dir(d.path()).unwrap().count(), 1);
    fs::write(&file, READY).unwrap();
    assert!(out(&run(d.path(), &["status"])).contains("`project-runner run` works"));
}

#[test]
fn run_refuses_beside_another_runner() {
    #[cfg(unix)]
    let d = tempfile::Builder::new()
        .prefix("pr")
        .tempdir_in("/tmp")
        .unwrap();
    #[cfg(not(unix))]
    let d = tempfile::tempdir().unwrap();
    fs::write(d.path().join("runner.json"), READY).unwrap();
    let _other = runner_link::Server::bind(d.path()).unwrap();
    let o = run(d.path(), &["run"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&o.stderr).contains("another runner"));
}

#[test]
fn serve_answers_the_app() {
    // A short folder: a socket's path is limited to about 100 bytes.
    #[cfg(unix)]
    let d = tempfile::Builder::new()
        .prefix("pr")
        .tempdir_in("/tmp")
        .unwrap();
    #[cfg(not(unix))]
    let d = tempfile::tempdir().unwrap();
    fs::write(
        d.path().join("runner.json"),
        r#"{"enabled":true,"repositories":["o/a"]}"#,
    )
    .unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_project-runner"))
        .arg("serve")
        .env("PROJECT_EXPLORER_DATA", d.path())
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let mut reply = runner_link::request(d.path(), &Request::Status {});
    for _ in 0..200 {
        if reply.is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
        reply = runner_link::request(d.path(), &Request::Status {});
    }
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(matches!(reply.unwrap(), Reply::Status { .. }));

    // A killed runner leaves its files behind: the app sees that it is not running.
    assert!(runner_link::control_dir(d.path()).join("secret").exists());
    assert!(matches!(
        runner_link::request(d.path(), &Request::Status {}),
        Err(runner_link::Error::NotRunning)
    ));
}

#[test]
fn stop_and_resume_work_with_the_runner_off() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("data");
    for _ in 0..2 {
        assert!(run(&dir, &["stop"]).status.success());
    }
    assert!(out(&run(&dir, &["status"])).starts_with("The global stop is on"));
    for _ in 0..2 {
        assert!(run(&dir, &["resume"]).status.success());
    }
    assert!(out(&run(&dir, &["status"])).starts_with("The runner is off"));
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
}

#[test]
fn unknown_arguments_are_refused() {
    let d = tempfile::tempdir().unwrap();
    for args in [&[][..], &["enable"], &["jobs", "extra"]] {
        assert_eq!(run(d.path(), args).status.code(), Some(2));
    }
}

/// Only refusals: each ends before the OS keychain is opened, which no test may touch.
#[test]
fn a_token_is_never_taken_from_arguments_and_bad_input_is_not_stored() {
    let d = tempfile::tempdir().unwrap();
    let o = run(d.path(), &["token", "set", "test_token_0000000000000000"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(!String::from_utf8_lossy(&o.stderr).contains("test_token"));
    // `output` gives the program an empty standard input.
    let o = run(d.path(), &["token", "set"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&o.stderr).contains("not a GitHub token"));
    assert_eq!(fs::read_dir(d.path()).unwrap().count(), 0);
}

#[test]
fn check_needs_the_runner_on_and_the_repository_listed() {
    let d = tempfile::tempdir().unwrap();
    let o = run(d.path(), &["check", "o/a"]);
    assert!(String::from_utf8_lossy(&o.stderr).contains("The runner is off"));
    fs::write(
        d.path().join("runner.json"),
        r#"{"enabled":true,"repositories":["o/a"]}"#,
    )
    .unwrap();
    let o = run(d.path(), &["check", "o/other"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&o.stderr).contains("not enabled"));
}

#[test]
fn stop_and_resume_are_written_to_the_audit_log() {
    let d = tempfile::tempdir().unwrap();
    fs::write(
        d.path().join("runner.json"),
        r#"{"enabled":true,"repositories":["o/a"]}"#,
    )
    .unwrap();
    assert!(run(d.path(), &["stop"]).status.success());
    assert!(run(d.path(), &["resume"]).status.success());
    project_runner::stop::pause(d.path(), "o/a").unwrap();
    assert!(out(&run(d.path(), &["status"])).contains("Paused by you: o/a"));
    let store = Store::open_read_only(d.path()).unwrap().unwrap();
    let lines: Vec<String> = store
        .latest_audit(9)
        .unwrap()
        .into_iter()
        .map(|l| l.action)
        .collect();
    assert_eq!(lines, ["resume all", "stop all"]);
}
