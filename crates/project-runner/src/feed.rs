//! Each job's live telemetry, for the app's Live tab (lead runner spec, sections 4.5 and 4.7).
//!
//! [`run_recorded`] runs one adapter turn and keeps what it reports in `control/live/<job>.json` in
//! the app's data folder: token counts, the estimate, the session id and the latest tool names and file
//! paths. Never file contents, command output or message text. It is under `control/` so the rule that
//! keeps an agent out of that folder covers it too. It is display data: nothing decides anything from
//! it, and a write that fails never affects the turn.
//!
//! [`crate::merge_loop`] calls it for every turn. Nothing in the binary runs that loop yet.

use crate::adapter::{Adapter, AgentEvent, Error, JobSpec, Outcome, Report, StopFlag};
use crate::store::{is_unsafe_to_show, Job};
use runner_link::{Feed, Step, Tokens};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// The latest steps that are kept.
pub const MAX_STEPS: usize = 20;
/// The largest feed file that is read.
const MAX_FILE: u64 = 64 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Saved {
    /// Ids start again if the database is removed, so a feed names the job it belongs to.
    repository: String,
    item_id: String,
    feed: Feed,
}

fn folder(data_dir: &Path) -> PathBuf {
    runner_link::control_dir(data_dir).join("live")
}

fn file(data_dir: &Path, job: i64) -> PathBuf {
    folder(data_dir).join(format!("{job}.json"))
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or_default()
}

/// Text from an agent, made safe to show and at most `max` bytes long.
fn clean(s: &str, max: usize) -> String {
    let mut out = String::new();
    for c in s.chars() {
        let c = if is_unsafe_to_show(c) { '?' } else { c };
        if out.len() + c.len_utf8() > max {
            break;
        }
        out.push(c);
    }
    out
}

/// The limits every feed keeps to, applied on writing and again on reading.
fn bounded(mut f: Feed) -> Feed {
    f.session_id = f.session_id.map(|s| clean(&s, 100));
    f.model = f.model.map(|s| clean(&s, 100));
    f.outcome = f.outcome.map(|s| clean(&s, 40));
    f.not_contained = f.not_contained.map(|s| clean(&s, 500));
    let extra = f.steps.len().saturating_sub(MAX_STEPS);
    f.steps.drain(..extra);
    for s in &mut f.steps {
        s.tool = clean(&s.tool, 64);
        s.path = s.path.take().map(|p| clean(&p, 200));
    }
    f
}

/// What was recorded for this job. `None` for no file, an unreadable one or another job's.
pub fn read(data_dir: &Path, job: &Job) -> Option<Feed> {
    let path = file(data_dir, job.id);
    for dir in [runner_link::control_dir(data_dir), folder(data_dir)] {
        fs::symlink_metadata(dir).ok()?.is_dir().then_some(())?;
    }
    fs::symlink_metadata(&path).ok()?.is_file().then_some(())?;
    let mut text = Vec::new();
    fs::File::open(&path)
        .ok()?
        .take(MAX_FILE)
        .read_to_end(&mut text)
        .ok()?;
    let saved: Saved = serde_json::from_slice(&text).ok()?;
    (saved.repository == job.repository
        && saved.item_id == job.item_id
        && saved.feed.started_at >= job.created_at)
        .then(|| bounded(saved.feed))
}

fn private_dir(dir: &Path) -> io::Result<()> {
    // Only Unix sets a mode on it.
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut make = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut make, 0o700);
    match make.create(dir) {
        Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
        _ => {}
    }
    if fs::symlink_metadata(dir)?.is_dir() {
        Ok(())
    } else {
        Err(io::ErrorKind::PermissionDenied.into())
    }
}

/// Writes beside the file and renames over it, so a reader never sees half a feed.
fn write(data_dir: &Path, job: &Job, feed: &Feed) -> io::Result<()> {
    private_dir(&runner_link::control_dir(data_dir))?;
    private_dir(&folder(data_dir))?;
    let path = file(data_dir, job.id);
    let new = path.with_extension(format!("new-{}", std::process::id()));
    let body = serde_json::to_vec(&Saved {
        repository: job.repository.clone(),
        item_id: job.item_id.clone(),
        feed: bounded(feed.clone()),
    })?;
    let _ = fs::remove_file(&new);
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(&new)?.write_all(&body)?;
    fs::rename(&new, &path)
}

fn plus(a: Tokens, b: crate::adapter::Tokens) -> Tokens {
    Tokens {
        input: a.input.saturating_add(b.input),
        output: a.output.saturating_add(b.output),
        cache_creation: a.cache_creation.saturating_add(b.cache_creation),
        cache_read: a.cache_read.saturating_add(b.cache_read),
    }
}

fn outcome_word(o: Outcome) -> &'static str {
    match o {
        Outcome::Succeeded => "succeeded",
        Outcome::AgentError => "agent error",
        Outcome::LimitHit => "limit hit",
        Outcome::TimedOut => "timed out",
        Outcome::Stalled => "stalled",
        Outcome::Stopped => "stopped",
        Outcome::Malformed => "unreadable output",
        Outcome::OutputTooLarge => "too much output",
        Outcome::Refused => "refused",
    }
}

/// Runs one turn of `job`'s agent and records it, handing each event on to `sink`. A further turn of
/// the same job adds to the totals of the earlier ones.
pub fn run_recorded(
    adapter: &dyn Adapter,
    data_dir: &Path,
    job: &Job,
    spec: &JobSpec,
    stop: &StopFlag,
    sink: &mut dyn FnMut(&AgentEvent),
) -> Result<Report, Error> {
    let mut feed = match read(data_dir, job) {
        Some(mut earlier) => {
            // A turn with no outcome never finished (its runner was killed), so it gave no estimate.
            earlier.estimate_incomplete |= earlier.outcome.is_none();
            earlier
        }
        None => Feed {
            started_at: now(),
            ..Feed::default()
        },
    };
    let before = feed.tokens;
    feed.updated_at = now();
    feed.outcome = None;
    feed.not_contained = adapter.containment().warning();
    let _ = write(data_dir, job, &feed);

    let result = adapter.run(spec, stop, &mut |event| {
        feed.updated_at = now();
        match event {
            AgentEvent::Started { session_id, model } => {
                feed.session_id = Some(session_id.clone());
                feed.model = Some(model.clone());
            }
            AgentEvent::Step { tool, path } => {
                feed.step_count = feed.step_count.saturating_add(1);
                feed.steps.push(Step {
                    at: feed.updated_at,
                    tool: tool.clone(),
                    path: path.clone(),
                });
                let extra = feed.steps.len().saturating_sub(MAX_STEPS);
                feed.steps.drain(..extra);
            }
            AgentEvent::Usage(running) => feed.tokens = plus(before, *running),
            // The turn count is for the job limits; the feed does not show it.
            AgentEvent::Turn(_) => {}
        }
        let _ = write(data_dir, job, &feed);
        sink(event);
    });

    feed.updated_at = now();
    match &result {
        Ok(report) => {
            feed.outcome = Some(outcome_word(report.outcome).into());
            feed.tokens = plus(before, report.usage);
            match report.estimated_usd {
                Some(usd) => {
                    // A negative or broken figure becomes zero in the cast.
                    let micros = (usd * 1e6).round() as u64;
                    let so_far = feed.estimated_usd_micros.unwrap_or(0);
                    feed.estimated_usd_micros = Some(so_far.saturating_add(micros));
                }
                None => feed.estimate_incomplete = true,
            }
        }
        Err(_) => feed.outcome = Some("not started".into()),
    }
    let _ = write(data_dir, job, &feed);
    result
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::adapter::fake::FakeAdapter;
    use crate::adapter::Timeouts;
    use crate::state::State;
    use std::time::Duration;

    fn spec() -> JobSpec {
        JobSpec {
            worktree: PathBuf::new(),
            scratch: PathBuf::new(),
            item_id: String::new(),
            item_text: String::new(),
            tracker_file: String::new(),
            lead_prompt: String::new(),
            step: crate::state::TurnStep::Build,
            feedback: None,
            model: None,
            shell: true,
            allow_commands: Vec::new(),
            deny_read: Vec::new(),
            commit_name: String::new(),
            commit_email: String::new(),
            timeouts: Timeouts {
                wall: Duration::ZERO,
                idle: None,
                grace: Duration::ZERO,
            },
            max_usd: None,
            accept_not_contained: false,
        }
    }

    fn usage(input: u64) -> crate::adapter::Tokens {
        crate::adapter::Tokens {
            input,
            output: 2,
            cache_creation: 3,
            cache_read: 4,
        }
    }

    fn fake(steps: usize, path: &str, estimated_usd: Option<f64>) -> FakeAdapter {
        let mut events = vec![AgentEvent::Started {
            session_id: "s".into(),
            model: "m".into(),
        }];
        events.extend((0..steps).map(|_| AgentEvent::Step {
            tool: "Edit".into(),
            path: Some(path.into()),
        }));
        events.push(AgentEvent::Usage(usage(5)));
        FakeAdapter {
            events,
            report: Report {
                outcome: Outcome::Succeeded,
                session_id: Some("s".into()),
                usage: usage(10),
                estimated_usd,
                duration: Duration::ZERO,
                turns: 1,
                steps: steps as u64,
                unread_lines: 0,
            },
        }
    }

    pub(crate) fn play(data_dir: &Path, job: &Job, steps: usize) {
        play_path(data_dir, job, steps, "src/a.rs");
    }

    pub(crate) fn play_path(data_dir: &Path, job: &Job, steps: usize, path: &str) {
        let adapter = fake(steps, path, Some(0.25));
        run_recorded(
            &adapter,
            data_dir,
            job,
            &spec(),
            &StopFlag::default(),
            &mut |_| {},
        )
        .unwrap();
    }

    fn job(id: i64, item_id: &str) -> Job {
        Job {
            id,
            repository: "o/a".into(),
            item_id: item_id.into(),
            state: State::Building,
            attempts: 1,
            pr: None,
            merged: false,
            created_at: 0,
            updated_at: 0,
        }
    }

    #[test]
    fn turns_add_up_and_only_the_latest_steps_are_kept() {
        let d = tempfile::tempdir().unwrap();
        let j = job(1, "i1");
        assert_eq!(read(d.path(), &j), None);
        play(d.path(), &j, MAX_STEPS + 5);
        let first = read(d.path(), &j).unwrap();
        assert_eq!(first.steps.len(), MAX_STEPS);
        assert_eq!(first.step_count, MAX_STEPS as u64 + 5);
        // The report's total replaces the running one.
        assert_eq!(first.tokens.input, 10);
        assert_eq!(first.estimated_usd_micros, Some(250_000));
        assert!(!first.estimate_incomplete);
        assert_eq!(first.outcome.as_deref(), Some("succeeded"));
        assert_eq!(first.model.as_deref(), Some("m"));

        let mut seen = 0;
        run_recorded(
            &fake(1, "b", None),
            d.path(),
            &j,
            &spec(),
            &StopFlag::default(),
            &mut |_| {
                seen += 1;
                // While the turn runs, the file is current and has no outcome.
                assert_eq!(read(d.path(), &j).unwrap().outcome, None);
            },
        )
        .unwrap();
        assert_eq!(seen, 3);
        let second = read(d.path(), &j).unwrap();
        assert_eq!((second.tokens.input, second.tokens.cache_read), (20, 8));
        assert_eq!(second.estimated_usd_micros, Some(250_000));
        assert!(second.estimate_incomplete);
        assert_eq!(second.step_count, MAX_STEPS as u64 + 6);
        assert_eq!(second.started_at, first.started_at);
    }

    #[test]
    fn a_turn_that_never_finished_leaves_the_estimate_incomplete() {
        let d = tempfile::tempdir().unwrap();
        let j = job(1, "i1");
        play(d.path(), &j, 1);
        let mut cut = read(d.path(), &j).unwrap();
        cut.outcome = None;
        write(d.path(), &j, &cut).unwrap();
        play(d.path(), &j, 1);
        let after = read(d.path(), &j).unwrap();
        assert_eq!(after.estimated_usd_micros, Some(500_000));
        assert!(after.estimate_incomplete);
    }

    #[test]
    fn another_jobs_file_and_unsafe_text_are_not_shown() {
        let d = tempfile::tempdir().unwrap();
        let j = job(1, "i1");
        play_path(
            d.path(),
            &j,
            1,
            &format!("a\u{1b}\u{202e}{}", "é".repeat(300)),
        );
        let path = read(d.path(), &j).unwrap().steps[0].path.clone().unwrap();
        assert!(path.starts_with("a??é") && path.len() <= 200);
        // The same id for another item, or for a job approved after the file was started.
        assert_eq!(read(d.path(), &job(1, "i2")), None);
        let later = Job {
            created_at: i64::MAX,
            ..job(1, "i1")
        };
        assert_eq!(read(d.path(), &later), None);
        fs::write(file(d.path(), 1), "{").unwrap();
        assert_eq!(read(d.path(), &j), None);
    }

    #[cfg(unix)]
    #[test]
    fn the_feed_is_the_owners_alone_and_a_linked_folder_is_not_used() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let j = job(1, "i1");
        play(d.path(), &j, 1);
        let mode = |p: PathBuf| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(folder(d.path())), 0o700);
        assert_eq!(mode(file(d.path(), 1)), 0o600);

        let other = tempfile::tempdir().unwrap();
        fs::remove_dir_all(folder(d.path())).unwrap();
        std::os::unix::fs::symlink(other.path(), folder(d.path())).unwrap();
        play(d.path(), &j, 1);
        assert_eq!(fs::read_dir(other.path()).unwrap().count(), 0);
        assert_eq!(read(d.path(), &j), None);
    }
}
