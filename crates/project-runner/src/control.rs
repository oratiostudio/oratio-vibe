//! What the runner answers on the app's local socket (`runner-link`, phase D1).
//!
//! Only the reads `status` and `live` are answered. `approve`, `start`, `pause` and `stop` are checked and then refused as
//! unsupported, so nothing here changes a job or starts anything (the controls are phase D3).

use crate::state::State;
use crate::store::{is_unsafe_to_show, Job, Store};
use crate::{feed, settings};
use runner_link::{JobSummary, LiveJob, Refusal, Reply, Request, Server, MAX_REPLY};
use std::cmp::Reverse;
use std::path::Path;
use std::time::Duration;

/// The most jobs that are reported.
const MAX_JOBS: usize = 200;
/// The most jobs with their feeds in one answer.
const MAX_LIVE_JOBS: usize = 20;
/// Shorter than the time the app waits, so a locked database is answered with a refusal.
const DATABASE_WAIT: Duration = Duration::from_secs(2);

/// Opens the socket, only if the settings file turns the runner on.
pub fn bind(data_dir: &Path) -> Result<Server, String> {
    settings::load(data_dir).map_err(|why| format!("The runner is off: {why}."))?;
    Server::bind(data_dir).map_err(|e| format!("The runner cannot listen: {e}."))
}

/// The settings are read for every request, so turning the runner off takes effect at once.
pub fn handle(data_dir: &Path, request: Request) -> Reply {
    answer(data_dir, request).unwrap_or_else(|reason| Reply::Refused { reason })
}

fn answer(data_dir: &Path, request: Request) -> Result<Reply, Refusal> {
    let enabled = settings::load(data_dir).map_err(|_| Refusal::Off)?;
    let listed = |name: &str| {
        let name = settings::repository(name).ok_or(Refusal::Invalid)?;
        enabled
            .allows(&name)
            .then_some(())
            .ok_or(Refusal::NotEnabled)
    };
    let numbered = |job: i64| (job > 0).then_some(()).ok_or(Refusal::Invalid);
    match request {
        Request::Status {} => return status(data_dir),
        Request::Live {} => return live(data_dir),
        Request::Approve {
            repository,
            item_id,
        } => {
            listed(&repository)?;
            let ok = !item_id.trim().is_empty()
                && item_id.len() <= 64
                && !item_id.chars().any(is_unsafe_to_show);
            ok.then_some(()).ok_or(Refusal::Invalid)?;
        }
        Request::Pause { repository } => listed(&repository)?,
        Request::Start { job } | Request::Stop { job } => numbered(job)?,
    }
    Err(Refusal::Unsupported)
}

/// At most `max`, in id order. Running jobs are kept first, then other unfinished ones, then done
/// ones; the newest of each.
fn reported(mut jobs: Vec<Job>, max: usize) -> Vec<Job> {
    jobs.sort_by_key(|j| {
        let rank = match j.state {
            s if s.is_running() => 0,
            State::Done => 2,
            _ => 1,
        };
        (rank, Reverse(j.id))
    });
    jobs.truncate(max);
    jobs.sort_by_key(|j| j.id);
    jobs
}

fn read_jobs(data_dir: &Path) -> Result<(Vec<Job>, u32), Refusal> {
    let read = || -> crate::store::Result<_> {
        Ok(
            match Store::open_read_only_within(data_dir, DATABASE_WAIT)? {
                Some(store) => (store.jobs()?, store.running()?),
                None => (Vec::new(), 0),
            },
        )
    };
    read().map_err(|_| Refusal::Unavailable)
}

/// The database can be edited by hand, so nothing from it reaches the app able to steer the display.
fn shown(s: &str) -> String {
    s.chars()
        .take(200)
        .map(|c| if is_unsafe_to_show(c) { '?' } else { c })
        .collect()
}

fn summary(j: &Job) -> JobSummary {
    JobSummary {
        id: j.id,
        repository: shown(&j.repository),
        item_id: shown(&j.item_id),
        state: j.state.code().to_string(),
        pr: j.pr.map(|p| p.number),
        updated_at: j.updated_at,
    }
}

fn status(data_dir: &Path) -> Result<Reply, Refusal> {
    let (jobs, running) = read_jobs(data_dir)?;
    let truncated = jobs.len() > MAX_JOBS;
    Ok(Reply::Status {
        jobs: reported(jobs, MAX_JOBS).iter().map(summary).collect(),
        running,
        truncated,
    })
}

fn live(data_dir: &Path) -> Result<Reply, Refusal> {
    let (jobs, running) = read_jobs(data_dir)?;
    let truncated = jobs.len() > MAX_LIVE_JOBS;
    let jobs = reported(jobs, MAX_LIVE_JOBS)
        .iter()
        .map(|j| LiveJob {
            job: summary(j),
            created_at: j.created_at,
            feed: feed::read(data_dir, j),
        })
        .collect();
    Ok(fitted(jobs, running, truncated))
}

/// Long paths can fill more than one answer holds, so the oldest steps go first.
fn fitted(mut jobs: Vec<LiveJob>, running: u32, truncated: bool) -> Reply {
    let mut keep = feed::MAX_STEPS;
    loop {
        let reply = Reply::Live {
            jobs: jobs.clone(),
            running,
            truncated,
        };
        let fits = serde_json::to_vec(&reply).is_ok_and(|b| b.len() <= MAX_REPLY);
        if fits || keep == 0 {
            return reply;
        }
        keep /= 2;
        for f in jobs.iter_mut().filter_map(|j| j.feed.as_mut()) {
            let extra = f.steps.len().saturating_sub(keep);
            f.steps.drain(..extra);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Approval;
    use std::fs;

    const ON: &str = r#"{"enabled":true,"repositories":["o/a"]}"#;

    /// A short folder: a socket's path is limited to about 100 bytes.
    fn folder(settings_text: Option<&str>) -> tempfile::TempDir {
        #[cfg(unix)]
        let d = tempfile::Builder::new()
            .prefix("pr")
            .tempdir_in("/tmp")
            .unwrap();
        #[cfg(not(unix))]
        let d = tempfile::tempdir().unwrap();
        if let Some(text) = settings_text {
            fs::write(settings::settings_file(d.path()), text).unwrap();
        }
        d
    }

    fn approve(store: &mut Store, n: usize) {
        let (item_id, text) = (format!("i{n}"), format!("item text {n}"));
        store
            .approve(
                &Approval {
                    repository: "o/a",
                    item_id: &item_id,
                    tracker_file: "ROADMAP.md",
                    item_text: &text,
                    prompt: b"prompt",
                },
                n as i64,
            )
            .unwrap();
    }

    fn refused(reason: Refusal) -> Reply {
        Reply::Refused { reason }
    }

    #[test]
    fn nothing_listens_unless_the_runner_is_on() {
        for settings_text in [None, Some("{"), Some(r#"{"enabled":false}"#)] {
            let d = folder(settings_text);
            assert!(bind(d.path()).is_err());
            assert!(!runner_link::control_dir(d.path()).exists());
            assert_eq!(handle(d.path(), Request::Status {}), refused(Refusal::Off));
        }
        assert!(bind(folder(Some(ON)).path()).is_ok());
    }

    #[test]
    fn status_reports_the_newest_jobs_without_item_text() {
        let d = folder(Some(ON));
        let empty = Reply::Status {
            jobs: Vec::new(),
            running: 0,
            truncated: false,
        };
        assert_eq!(handle(d.path(), Request::Status {}), empty);

        let mut store = Store::open(d.path()).unwrap();
        for n in 0..=MAX_JOBS {
            approve(&mut store, n);
        }
        let reply = handle(d.path(), Request::Status {});
        assert!(!serde_json::to_string(&reply).unwrap().contains("item text"));
        let Reply::Status {
            jobs,
            running,
            truncated,
        } = reply
        else {
            panic!("not a status")
        };
        assert_eq!((jobs.len(), running, truncated), (MAX_JOBS, 0, true));
        assert_eq!(jobs[0].item_id, "i1");
        assert_eq!(jobs[0].state, "queued");
    }

    #[test]
    fn unfinished_jobs_are_kept_before_newer_ones() {
        let job = |id: i64, state| Job {
            id,
            repository: "o/a".into(),
            item_id: format!("i{id}"),
            state,
            attempts: 0,
            pr: None,
            merged: false,
            created_at: 0,
            updated_at: 0,
        };
        let ids = |jobs: Vec<Job>| {
            reported(jobs, MAX_JOBS)
                .iter()
                .map(|j| j.id)
                .collect::<Vec<_>>()
        };
        let newer = 3..3 + MAX_JOBS as i64;

        // Newer queued jobs push out a parked one, never a running one.
        let mut jobs = vec![job(1, State::Building), job(2, State::Parked)];
        jobs.extend(newer.clone().map(|id| job(id, State::Queued)));
        let kept = ids(jobs);
        assert_eq!(kept.len(), MAX_JOBS);
        assert_eq!(kept[..2], [1, 4]);

        // Newer done jobs push out neither.
        let mut jobs = vec![job(1, State::Building), job(2, State::Parked)];
        jobs.extend(newer.map(|id| job(id, State::Done)));
        let kept = ids(jobs);
        assert_eq!(kept.len(), MAX_JOBS);
        assert_eq!(kept[..3], [1, 2, 5]);
    }

    #[test]
    fn a_locked_database_is_refused_before_the_app_gives_up() {
        let d = folder(Some(ON));
        approve(&mut Store::open(d.path()).unwrap(), 1);
        let server = bind(d.path()).unwrap();
        let dir = d.path().to_path_buf();
        std::thread::spawn(move || server.serve(move |r| handle(&dir, r)));
        let lock = rusqlite::Connection::open(crate::store::database_file(d.path())).unwrap();
        lock.execute_batch("BEGIN EXCLUSIVE").unwrap();

        let reply = runner_link::request(d.path(), &Request::Status {}).unwrap();
        assert_eq!(reply, refused(Refusal::Unavailable));
    }

    #[test]
    fn live_reports_what_the_adapter_said_over_the_socket() {
        let d = folder(Some(ON));
        let mut store = Store::open(d.path()).unwrap();
        approve(&mut store, 1);
        approve(&mut store, 2);
        let jobs = store.jobs().unwrap();
        crate::feed::tests::play(d.path(), &jobs[0], 3);

        let server = bind(d.path()).unwrap();
        let dir = d.path().to_path_buf();
        std::thread::spawn(move || server.serve(move |r| handle(&dir, r)));
        let reply = runner_link::request(d.path(), &Request::Live {}).unwrap();
        assert!(!serde_json::to_string(&reply).unwrap().contains("item text"));
        let Reply::Live {
            jobs,
            running,
            truncated,
        } = reply
        else {
            panic!("not live")
        };
        assert_eq!((jobs.len(), running, truncated), (2, 0, false));
        let feed = jobs[0].feed.as_ref().unwrap();
        assert_eq!((feed.step_count, feed.steps.len()), (3, 3));
        assert_eq!(feed.session_id.as_deref(), Some("s"));
        assert!(jobs[1].feed.is_none());
    }

    #[test]
    fn a_full_live_answer_fits_the_link() {
        let d = folder(Some(ON));
        let mut store = Store::open(d.path()).unwrap();
        for n in 0..=MAX_LIVE_JOBS {
            approve(&mut store, n);
        }
        // Back slashes double in length when written as JSON.
        for job in store.jobs().unwrap() {
            crate::feed::tests::play_path(d.path(), &job, feed::MAX_STEPS, &"\\".repeat(300));
        }
        let reply = handle(d.path(), Request::Live {});
        assert!(serde_json::to_vec(&reply).unwrap().len() <= MAX_REPLY);
        let Reply::Live {
            jobs, truncated, ..
        } = reply
        else {
            panic!("not live")
        };
        assert_eq!((jobs.len(), truncated), (MAX_LIVE_JOBS, true));
        assert!(jobs
            .iter()
            .all(|j| j.feed.as_ref().is_some_and(|f| !f.steps.is_empty())));
    }

    #[test]
    fn controls_are_checked_and_change_nothing() {
        let d = folder(Some(ON));
        let mut store = Store::open(d.path()).unwrap();
        approve(&mut store, 1);
        let before = (store.jobs().unwrap(), store.audit().unwrap());

        let approval = |repository: &str, item_id: &str| Request::Approve {
            repository: repository.into(),
            item_id: item_id.into(),
        };
        let pause = |repository: &str| Request::Pause {
            repository: repository.into(),
        };
        for (request, reason) in [
            (approval("O/A", "i2"), Refusal::Unsupported),
            (approval("o/b", "i2"), Refusal::NotEnabled),
            (approval("o/a", " "), Refusal::Invalid),
            (approval("o/a", "a\u{1b}b"), Refusal::Invalid),
            (approval("o/a", &"x".repeat(65)), Refusal::Invalid),
            (pause("o/a"), Refusal::Unsupported),
            (pause("../a"), Refusal::Invalid),
            (Request::Start { job: 1 }, Refusal::Unsupported),
            (Request::Start { job: 0 }, Refusal::Invalid),
            (Request::Stop { job: 1 }, Refusal::Unsupported),
            (Request::Stop { job: -1 }, Refusal::Invalid),
        ] {
            assert_eq!(
                handle(d.path(), request.clone()),
                refused(reason),
                "{request:?}"
            );
        }
        assert_eq!((store.jobs().unwrap(), store.audit().unwrap()), before);
    }

    #[test]
    fn the_app_reads_status_over_the_socket_until_the_runner_is_turned_off() {
        let d = folder(Some(ON));
        approve(&mut Store::open(d.path()).unwrap(), 1);
        let server = bind(d.path()).unwrap();
        let dir = d.path().to_path_buf();
        std::thread::spawn(move || server.serve(move |r| handle(&dir, r)));

        let ask = || runner_link::request(d.path(), &Request::Status {}).unwrap();
        assert!(matches!(ask(), Reply::Status { jobs, .. } if jobs.len() == 1));
        fs::write(settings::settings_file(d.path()), r#"{"enabled":false}"#).unwrap();
        assert_eq!(ask(), refused(Refusal::Off));
    }
}
