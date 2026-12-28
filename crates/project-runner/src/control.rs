//! What the runner answers on the app's local socket (`runner-link`, phase D1).
//!
//! The reads are `status`, `live` and `audit`. The controls (phase D3) park a job, queue a stopped one
//! again, pause or resume a repository, set or lift the global stop, and approve one item
//! ([`crate::approve`], with `candidates` to read it first). **None of them launches an agent.** What the owner does is written to
//! the audit log: before the change when it lets more happen, after it when it stops something, so a
//! database that cannot be written never keeps the owner from stopping.

use crate::credentials::{CredentialStore, Keychain, Token};
use crate::github::{Gh, GitHub};
use crate::merge_loop::MAX_FIX_TURNS;
use crate::state::MAX_ATTEMPTS;
use crate::state::{Event, State};
use crate::store::{self, is_unsafe_to_show, Job, JobFacts, Store};
use crate::{approve, feed, settings, stop};
use runner_link::{
    AuditRecord, JobSummary, Limits, LiveJob, Refusal, Reply, Request, Server, Used, MAX_REPLY,
};
use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The most jobs that are reported.
const MAX_JOBS: usize = 200;
/// The most jobs with their feeds in one answer.
const MAX_LIVE_JOBS: usize = 20;
/// The most audit entries in one answer.
const MAX_AUDIT: usize = 100;
/// Shorter than the time the app waits, so a locked database is answered with a refusal.
const DATABASE_WAIT: Duration = Duration::from_secs(2);
/// All of one request's GitHub reads, for the same reason.
const GITHUB_WAIT: Duration = Duration::from_millis(3500);

/// Opens the socket, only if the settings file turns the runner on.
pub fn bind(data_dir: &Path) -> Result<Server, String> {
    settings::load(data_dir).map_err(|why| format!("The runner is off: {why}."))?;
    let server = Server::bind(data_dir).map_err(|e| format!("The runner cannot listen: {e}."))?;
    // The reads never change the database, so one from an older version is brought up to date here, once no other runner
    // is listening: an older one could not read it any more. One that cannot be is reported by the reads.
    if store::database_file(data_dir).exists() {
        let _ = Store::open(data_dir);
    }
    Ok(server)
}

/// The settings are read for every request, so turning the runner off takes effect at once.
pub fn handle(data_dir: &Path, request: Request) -> Reply {
    handle_with(data_dir, request, &Keychain, |token| {
        Gh::find(token).map(|gh| gh.until(Instant::now() + GITHUB_WAIT))
    })
}

/// [`handle`] with the stored token and GitHub given, for tests.
fn handle_with<G: GitHub>(
    data_dir: &Path,
    request: Request,
    credentials: &dyn CredentialStore,
    connect: impl FnOnce(Token) -> Option<G>,
) -> Reply {
    answer(data_dir, request, credentials, connect)
        .unwrap_or_else(|reason| Reply::Refused { reason })
}

fn answer<G: GitHub>(
    data_dir: &Path,
    request: Request,
    credentials: &dyn CredentialStore,
    connect: impl FnOnce(Token) -> Option<G>,
) -> Result<Reply, Refusal> {
    // Stopping works with the runner on or off, as `project-runner stop` does.
    if request == (Request::StopAll {}) {
        stop::stop(data_dir).map_err(|_| Refusal::Unavailable)?;
        let _ = record(data_dir, "stop all", None);
        return Ok(Reply::Done {});
    }
    let enabled = settings::load(data_dir).map_err(|_| Refusal::Off)?;
    let listed = |name: &str| {
        let name = settings::repository(name).ok_or(Refusal::Invalid)?;
        enabled
            .allows(&name)
            .then_some(name)
            .ok_or(Refusal::NotEnabled)
    };
    let numbered = |job: i64| (job > 0).then_some(()).ok_or(Refusal::Invalid);
    match request {
        Request::Status {} => return status(data_dir),
        Request::Live {} => return live(data_dir, &enabled),
        Request::Audit {} => return audit(data_dir),
        Request::Candidates { repository, file } => {
            let found = approve::candidates(&enabled, &repository, &file, credentials, connect)?;
            return Ok(fitted(Reply::Candidates {
                repository: found.repository,
                file: found.file,
                branch: found.branch,
                prompt: found.prompt,
                items: found.items,
                truncated: found.truncated,
            }));
        }
        Request::Approve {
            repository,
            file,
            item_id,
            digest,
        } => {
            approve::approve(
                || Store::open_within(data_dir, DATABASE_WAIT),
                &enabled,
                &repository,
                &file,
                &item_id,
                &digest,
                credentials,
                connect,
                now(),
            )?;
        }
        Request::Pause { repository } => {
            let name = listed(&repository)?;
            stop::pause(data_dir, &name).map_err(|_| Refusal::Unavailable)?;
            let _ = record(data_dir, "pause", Some(&name));
        }
        Request::Resume { repository } => {
            let name = listed(&repository)?;
            record(data_dir, "resume", Some(&name))?;
            stop::unpause(data_dir, &name).map_err(|_| Refusal::Unavailable)?;
        }
        Request::ResumeAll {} => {
            record(data_dir, "resume all", None)?;
            stop::resume(data_dir).map_err(|_| Refusal::Unavailable)?;
        }
        // Stopping a job needs no listing: it only holds things back.
        Request::Stop { job } => {
            numbered(job)?;
            change(data_dir, job, Event::Park, |_| Ok(()))?;
        }
        Request::Start { job } => {
            numbered(job)?;
            change(data_dir, job, Event::Requeue, |repository| {
                listed(repository).map(drop)
            })?;
        }
        Request::StopAll {} => unreachable!("answered above"),
    }
    Ok(Reply::Done {})
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn record(data_dir: &Path, action: &'static str, repository: Option<&str>) -> Result<(), Refusal> {
    Store::open_within(data_dir, DATABASE_WAIT)
        .and_then(|mut s| s.record_owner_action(action, repository, now()))
        .map_err(|_| Refusal::Unavailable)
}

/// One owner's event for one job, after `allowed` has seen its repository.
fn change(
    data_dir: &Path,
    job: i64,
    event: Event,
    allowed: impl FnOnce(&str) -> Result<(), Refusal>,
) -> Result<(), Refusal> {
    let refusal = |e| match e {
        store::Error::NoSuchJob | store::Error::Illegal(_) => Refusal::NotPossible,
        _ => Refusal::Unavailable,
    };
    let mut store = Store::open_within(data_dir, DATABASE_WAIT).map_err(refusal)?;
    allowed(&store.job(job).map_err(refusal)?.repository)?;
    store.apply(job, event, now()).map_err(refusal)?;
    Ok(())
}

fn audit(data_dir: &Path) -> Result<Reply, Refusal> {
    let read = || -> store::Result<_> {
        Ok(
            match Store::open_read_only_within(data_dir, DATABASE_WAIT)? {
                Some(store) => store.latest_audit(MAX_AUDIT + 1)?,
                None => Vec::new(),
            },
        )
    };
    let mut lines = read().map_err(|_| Refusal::Unavailable)?;
    let truncated = lines.len() > MAX_AUDIT;
    lines.truncate(MAX_AUDIT);
    let entries = lines
        .into_iter()
        .map(|l| AuditRecord {
            id: l.id,
            at: l.at,
            action: shown(&l.action),
            job: l.job_id,
            repository: l.repository.as_deref().map(shown),
            state: l.to.as_deref().map(shown),
            reason: l.reason.as_deref().map(shown),
        })
        .collect();
    Ok(Reply::Audit { entries, truncated })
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

struct Records {
    jobs: Vec<Job>,
    running: u32,
    /// There were more than `max`.
    truncated: bool,
    facts: BTreeMap<i64, JobFacts>,
    used: BTreeMap<i64, Used>,
}

impl Records {
    fn facts(&self, j: &Job) -> JobFacts {
        self.facts.get(&j.id).cloned().unwrap_or_default()
    }
}

/// The jobs to report. What they used is read only `with_usage`.
fn read_jobs(data_dir: &Path, max: usize, with_usage: bool) -> Result<Records, Refusal> {
    let read = || -> store::Result<_> {
        let mut r = Records {
            jobs: Vec::new(),
            running: 0,
            truncated: false,
            facts: BTreeMap::new(),
            used: BTreeMap::new(),
        };
        let Some(store) = Store::open_read_only_within(data_dir, DATABASE_WAIT)? else {
            return Ok(r);
        };
        let jobs = store.jobs()?;
        r.truncated = jobs.len() > max;
        r.jobs = reported(jobs, max);
        r.running = store.running()?;
        r.facts = store.facts()?;
        for j in r.jobs.iter().filter(|_| with_usage) {
            let spent = store.spent(j.id)?;
            let used = Used {
                attempts: j.attempts,
                further_turns: r.facts(j).further_turns,
                tokens: spent.tokens.billable(),
                turns: spent.turns,
                seconds: spent.duration.as_secs(),
            };
            r.used.insert(j.id, used);
        }
        Ok(r)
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

fn summary(j: &Job, facts: &JobFacts) -> JobSummary {
    JobSummary {
        id: j.id,
        repository: shown(&j.repository),
        item_id: shown(&j.item_id),
        state: j.state.code().to_string(),
        pr: j.pr.map(|p| p.number),
        updated_at: j.updated_at,
        stopped_at: facts.stopped_at.map(|s| s.code().to_string()),
    }
}

fn status(data_dir: &Path) -> Result<Reply, Refusal> {
    let r = read_jobs(data_dir, MAX_JOBS, false)?;
    Ok(Reply::Status {
        jobs: r.jobs.iter().map(|j| summary(j, &r.facts(j))).collect(),
        running: r.running,
        truncated: r.truncated,
    })
}

fn live(data_dir: &Path, enabled: &settings::Enabled) -> Result<Reply, Refusal> {
    let r = read_jobs(data_dir, MAX_LIVE_JOBS, true)?;
    let jobs = r
        .jobs
        .iter()
        .map(|j| {
            let facts = r.facts(j);
            LiveJob {
                job: summary(j, &facts),
                created_at: j.created_at,
                feed: feed::read(data_dir, j),
                tool: facts.tool.as_deref().map(shown),
                model: facts.model.as_deref().map(shown),
                used: r.used.get(&j.id).copied(),
            }
        })
        .collect();
    let of = enabled.limits();
    let limits = Some(Limits {
        attempts: MAX_ATTEMPTS,
        further_turns: MAX_FIX_TURNS as u32,
        tokens: of.tokens,
        turns: of.turns,
        minutes: of.minutes,
    });
    let repositories: Vec<String> = enabled.repositories().map(String::from).collect();
    let paused = repositories
        .iter()
        .filter(|r| stop::is_paused(data_dir, r))
        .cloned()
        .collect();
    Ok(fitted(Reply::Live {
        jobs,
        running: r.running,
        truncated: r.truncated,
        stopped: stop::is_stopped(data_dir),
        repositories,
        paused,
        limits,
    }))
}

/// Long paths or item texts can fill more than one answer holds, so the oldest steps, or the last items,
/// go first.
fn fitted(mut reply: Reply) -> Reply {
    if let Reply::Candidates { .. } = reply {
        while !serde_json::to_vec(&reply).is_ok_and(|b| b.len() <= MAX_REPLY) {
            let Reply::Candidates {
                items, truncated, ..
            } = &mut reply
            else {
                break;
            };
            if items.pop().is_none() {
                break;
            }
            *truncated = true;
        }
        return reply;
    }
    let mut keep = feed::MAX_STEPS;
    loop {
        let fits = serde_json::to_vec(&reply).is_ok_and(|b| b.len() <= MAX_REPLY);
        if fits || keep == 0 {
            return reply;
        }
        keep /= 2;
        if let Reply::Live { jobs, .. } = &mut reply {
            for f in jobs.iter_mut().filter_map(|j| j.feed.as_mut()) {
                let extra = f.steps.len().saturating_sub(keep);
                f.steps.drain(..extra);
            }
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
                    name: &text,
                    short_text: &text,
                    item_text: &text,
                    others: &[],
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
            stopped,
            repositories,
            paused,
            limits,
        } = reply
        else {
            panic!("not live")
        };
        assert_eq!((jobs.len(), running, truncated), (2, 0, false));
        assert_eq!(
            (stopped, repositories, paused),
            (false, vec!["o/a".into()], vec![])
        );
        let feed = jobs[0].feed.as_ref().unwrap();
        assert_eq!((feed.step_count, feed.steps.len()), (3, 3));
        assert_eq!(feed.session_id.as_deref(), Some("s"));
        assert!(jobs[1].feed.is_none());
        let most = limits.unwrap();
        assert_eq!(
            (most.attempts, most.tokens, most.turns),
            (2, 2_000_000, 100)
        );
        // nothing was launched, so nothing ran
        assert_eq!(
            (&jobs[0].tool, jobs[0].used),
            (&None, Some(Used::default()))
        );
    }

    #[test]
    fn a_stopped_job_says_where_it_stopped_and_what_ran() {
        let d = folder(Some(ON));
        let mut store = Store::open(d.path()).unwrap();
        approve(&mut store, 1);
        store
            .launch(1, "ROADMAP.md", "item text 1", b"prompt", 2)
            .unwrap();
        let run = store.held_run(1).unwrap();
        let turn = store
            .begin_turn(run, crate::state::TurnStep::Build, "claude-code", 2)
            .unwrap();
        store.name_model(turn, "claude-x").unwrap();
        store.apply(1, Event::AgentStarted, 3).unwrap();
        store.apply(1, Event::Park, 4).unwrap();
        let Reply::Status { jobs, .. } = handle(d.path(), Request::Status {}) else {
            panic!("not a status")
        };
        assert_eq!(jobs[0].state, "parked");
        assert_eq!(jobs[0].stopped_at.as_deref(), Some("building"));
        let Reply::Live { jobs, .. } = handle(d.path(), Request::Live {}) else {
            panic!("not live")
        };
        assert_eq!(jobs[0].tool.as_deref(), Some("claude-code"));
        assert_eq!(jobs[0].model.as_deref(), Some("claude-x"));
        assert_eq!(jobs[0].used.unwrap().attempts, 1);
    }

    #[test]
    fn a_database_from_an_older_version_is_brought_up_to_date_when_the_runner_starts() {
        let d = folder(Some(ON));
        approve(&mut Store::open(d.path()).unwrap(), 1);
        let old = rusqlite::Connection::open(store::database_file(d.path())).unwrap();
        old.execute_batch("DROP TABLE turns; ALTER TABLE approvals DROP COLUMN name_sha256; PRAGMA user_version=4;")
            .unwrap();
        drop(old);
        let status = || handle(d.path(), Request::Status {});
        // not while another runner is listening, which could not read it any more
        let other = Server::bind(d.path()).unwrap();
        assert!(bind(d.path()).is_err());
        assert_eq!(status(), refused(Refusal::Unavailable));
        drop(other);
        let _server = bind(d.path()).unwrap();
        assert!(matches!(status(), Reply::Status { jobs, .. } if jobs.len() == 1));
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
    fn bad_controls_are_refused_and_change_nothing() {
        let d = folder(Some(ON));
        let mut store = Store::open(d.path()).unwrap();
        approve(&mut store, 1);
        let before = (store.jobs().unwrap(), store.latest_audit(99).unwrap());

        let approval = |repository: &str, file: &str| Request::Approve {
            repository: repository.into(),
            file: file.into(),
            item_id: "i0".into(),
            digest: "0".repeat(64),
        };
        let pause = |repository: &str| Request::Pause {
            repository: repository.into(),
        };
        let resume = |repository: &str| Request::Resume {
            repository: repository.into(),
        };
        for (request, reason) in [
            (approval("o/b", "ROADMAP.md"), Refusal::NotEnabled),
            (approval("../a", "ROADMAP.md"), Refusal::Invalid),
            (approval("o/a", "../ROADMAP.md"), Refusal::Invalid),
            (approval("o/a", "secrets.env"), Refusal::Invalid),
            (pause("o/b"), Refusal::NotEnabled),
            (pause("../a"), Refusal::Invalid),
            (resume("o/b"), Refusal::NotEnabled),
            (Request::Start { job: 0 }, Refusal::Invalid),
            (Request::Start { job: 9 }, Refusal::NotPossible),
            // Already queued.
            (Request::Start { job: 1 }, Refusal::NotPossible),
            (Request::Stop { job: -1 }, Refusal::Invalid),
            (Request::Stop { job: 9 }, Refusal::NotPossible),
        ] {
            assert_eq!(
                handle(d.path(), request.clone()),
                refused(reason),
                "{request:?}"
            );
        }
        assert_eq!(
            (store.jobs().unwrap(), store.latest_audit(99).unwrap()),
            before
        );
        assert!(!d.path().join("paused").exists());
    }

    #[test]
    fn the_app_reads_an_item_and_approves_it_without_launching() {
        use crate::approve::tests::{keys, Hub};
        let d = folder(Some(ON));
        let hub = Hub::default();
        let ask = |request| handle_with(d.path(), request, &keys(), |_| Some(hub.clone()));

        let Reply::Candidates { items, branch, .. } = ask(Request::Candidates {
            repository: "o/a".into(),
            file: "ROADMAP.md".into(),
        }) else {
            panic!("no candidates")
        };
        assert_eq!(branch, "main");
        let request = Request::Approve {
            repository: "o/a".into(),
            file: "ROADMAP.md".into(),
            item_id: items[0].item_id.clone(),
            digest: items[0].digest.clone().unwrap(),
        };
        assert_eq!(ask(request.clone()), Reply::Done {});
        assert_eq!(ask(request), refused(Refusal::Duplicate));
        let store = Store::open(d.path()).unwrap();
        assert_eq!(store.job(1).unwrap().state, State::Queued);
        assert_eq!(store.running().unwrap(), 0);
        assert_eq!(
            actions(d.path()),
            [(
                "approve".to_string(),
                Some(1),
                Some("o/a".to_string()),
                Some("queued".to_string())
            )]
        );
    }

    #[test]
    fn an_approval_with_the_runner_off_reads_nothing() {
        for settings_text in [None, Some(r#"{"enabled":false}"#)] {
            let d = folder(settings_text);
            let request = Request::Candidates {
                repository: "o/a".into(),
                file: "ROADMAP.md".into(),
            };
            let reply = handle_with(
                d.path(),
                request,
                &crate::approve::tests::keys(),
                |_| -> Option<crate::approve::tests::Hub> { panic!("GitHub was asked") },
            );
            assert_eq!(reply, refused(Refusal::Off));
        }
    }

    #[test]
    fn a_long_listing_is_cut_to_fit() {
        let item = runner_link::Candidate {
            item_id: "i0".into(),
            text: "x".repeat(MAX_REPLY / 10),
            line: 1,
            section: String::new(),
            digest: None,
        };
        let reply = fitted(Reply::Candidates {
            repository: "o/a".into(),
            file: "ROADMAP.md".into(),
            branch: "main".into(),
            prompt: String::new(),
            items: vec![item; 20],
            truncated: false,
        });
        assert!(serde_json::to_vec(&reply).unwrap().len() <= MAX_REPLY);
        assert!(matches!(
            reply,
            Reply::Candidates { truncated: true, ref items, .. } if !items.is_empty()
        ));
    }

    /// Action, job, repository and state.
    type Line = (String, Option<i64>, Option<String>, Option<String>);

    fn actions(dir: &Path) -> Vec<Line> {
        let Reply::Audit { entries, .. } = handle(dir, Request::Audit {}) else {
            panic!("not an audit")
        };
        entries
            .into_iter()
            .map(|e| (e.action, e.job, e.repository, e.state))
            .collect()
    }

    #[test]
    fn stop_parks_a_job_and_start_queues_it_without_launching() {
        let d = folder(Some(ON));
        let mut store = Store::open(d.path()).unwrap();
        approve(&mut store, 1);
        store
            .launch(1, "ROADMAP.md", "item text 1", b"prompt", 2)
            .unwrap();

        assert_eq!(handle(d.path(), Request::Stop { job: 1 }), Reply::Done {});
        assert_eq!(store.job(1).unwrap().state, State::Parked);
        assert_eq!(store.running().unwrap(), 0);
        // The process that held the turn learns it here, which ends the turn.
        assert!(store.heartbeat(1, 3).is_err());

        assert_eq!(handle(d.path(), Request::Start { job: 1 }), Reply::Done {});
        let job = store.job(1).unwrap();
        assert_eq!((job.state, job.attempts), (State::Queued, 1));
        let repo = Some("o/a".to_string());
        let line = |a: &str, s: &str| (a.to_string(), Some(1), repo.clone(), Some(s.to_string()));
        assert_eq!(
            actions(d.path())[..2],
            [line("requeue", "queued"), line("park", "parked")]
        );
    }

    #[test]
    fn a_job_of_an_unlisted_repository_can_be_stopped_but_not_started() {
        let d = folder(Some(ON));
        approve(&mut Store::open(d.path()).unwrap(), 1);
        fs::write(
            settings::settings_file(d.path()),
            r#"{"enabled":true,"repositories":["o/b"]}"#,
        )
        .unwrap();
        assert_eq!(handle(d.path(), Request::Stop { job: 1 }), Reply::Done {});
        assert_eq!(
            handle(d.path(), Request::Start { job: 1 }),
            refused(Refusal::NotEnabled)
        );
    }

    #[test]
    fn pause_and_stop_all_hold_back_every_launch_and_are_audited() {
        let d = folder(Some(ON));
        let mut store = Store::open(d.path()).unwrap();
        approve(&mut store, 1);
        let launch = |store: &mut Store| store.launch(1, "ROADMAP.md", "item text 1", b"prompt", 2);
        let repository = || "o/a".to_string();
        let flags = || match handle(d.path(), Request::Live {}) {
            Reply::Live {
                stopped, paused, ..
            } => (stopped, paused),
            other => panic!("{other:?}"),
        };

        let pause = Request::Pause {
            repository: repository(),
        };
        assert_eq!(handle(d.path(), pause), Reply::Done {});
        assert_eq!(flags(), (false, vec![repository()]));
        assert!(matches!(launch(&mut store), Err(store::Error::Paused)));
        assert_eq!(handle(d.path(), Request::StopAll {}), Reply::Done {});
        assert_eq!(flags(), (true, vec![repository()]));
        assert!(matches!(launch(&mut store), Err(store::Error::Stopped)));

        let resume = Request::Resume {
            repository: repository(),
        };
        assert_eq!(handle(d.path(), resume), Reply::Done {});
        assert_eq!(handle(d.path(), Request::ResumeAll {}), Reply::Done {});
        assert_eq!(flags(), (false, vec![]));

        let owner = |a: &str, r: Option<String>| (a.to_string(), None, r, None);
        assert_eq!(
            actions(d.path())[..4],
            [
                owner("resume all", None),
                owner("resume", Some(repository())),
                owner("stop all", None),
                owner("pause", Some(repository())),
            ]
        );
        // The job's own history has none of them.
        assert_eq!(store.audit().unwrap().len(), 1);
        assert!(launch(&mut store).is_ok());
    }

    #[test]
    fn stopping_works_when_off_or_without_a_database_but_resuming_does_not() {
        let d = folder(Some(r#"{"enabled":false}"#));
        assert_eq!(handle(d.path(), Request::StopAll {}), Reply::Done {});
        assert!(stop::is_stopped(d.path()));
        assert_eq!(
            handle(d.path(), Request::ResumeAll {}),
            refused(Refusal::Off)
        );
        assert!(stop::is_stopped(d.path()));

        // A database that cannot be written: stop, and do not resume unrecorded.
        let d = folder(Some(ON));
        fs::write(crate::store::database_file(d.path()), b"not a database").unwrap();
        assert_eq!(handle(d.path(), Request::StopAll {}), Reply::Done {});
        assert_eq!(
            handle(d.path(), Request::ResumeAll {}),
            refused(Refusal::Unavailable)
        );
        assert!(stop::is_stopped(d.path()));
    }

    #[test]
    fn the_audit_answer_holds_the_newest_entries() {
        let d = folder(Some(ON));
        assert!(actions(d.path()).is_empty());
        let mut store = Store::open(d.path()).unwrap();
        for n in 0..=MAX_AUDIT {
            approve(&mut store, n);
        }
        let Reply::Audit { entries, truncated } = handle(d.path(), Request::Audit {}) else {
            panic!("not an audit")
        };
        assert_eq!((entries.len(), truncated), (MAX_AUDIT, true));
        assert_eq!(entries[0].job, Some(MAX_AUDIT as i64 + 1));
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
