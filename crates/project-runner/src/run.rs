//! `project-runner run` (`docs/specs/agent-roles.md`, AR2): passes of the merge loop, one after the other, until the
//! owner stops it. It launches only what [`crate::merge_loop`] launches: items the owner approved, in listed
//! repositories that pass the check.
//!
//! The settings are read again before every pass. When they turn the runner off, or no longer hold what a run needs, it
//! ends. The caller holds the app's local socket ([`crate::control::bind`]), whose lock keeps a second one from starting.

use crate::adapter::{StopFlag, Timeouts};
use crate::merge_loop::{Config, Note, Runner};
use crate::settings::{self, Enabled};
use crate::state::State;
use crate::stop;
use crate::store::{self, is_unsafe_to_show, Store};
use crate::worktree::Identity;
use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

/// Between two passes. Each pass may read GitHub for jobs that lost their runner, whatever the feed says.
pub const PASS_EVERY: Duration = Duration::from_secs(30);
/// The longest one turn takes, unless the owner says otherwise. The job's own limit also holds.
const TURN: Duration = Duration::from_secs(60 * 60);
/// An agent that prints nothing for this long is taken to hang.
const IDLE: Duration = Duration::from_secs(10 * 60);
const GRACE: Duration = Duration::from_secs(10);

pub const EXAMPLE: &str =
    r#""run": {"commit_name": "Runner", "commit_email": "you@example.com", "not_contained": true}"#;

/// What the loop is started with, or what is missing.
pub fn config(enabled: &Enabled) -> Result<Config, String> {
    let Some(run) = enabled.run() else {
        return Err(format!(
            "the settings file has no `run` part. Add, after reading what it means: {EXAMPLE}"
        ));
    };
    if !run.not_contained {
        return Err(
            "no operating system sandbox holds the agent. If you accept that, set `not_contained` to true in the `run` part of the settings file"
                .into(),
        );
    }
    let wall = run
        .turn_minutes
        .map_or(TURN, |m| Duration::from_secs(m.saturating_mul(60)));
    Ok(Config {
        identity: Identity {
            name: run.commit_name.clone(),
            email: run.commit_email.clone(),
        },
        model: run.model.clone(),
        timeouts: Timeouts {
            wall,
            idle: Some(IDLE),
            grace: GRACE,
        },
        max_usd: None,
        accept_not_contained: true,
    })
}

/// What the owner can change between two passes.
type Look = (Enabled, bool, Vec<bool>, Vec<(i64, State)>);

fn look(data_dir: &Path, enabled: &Enabled, store: &Store) -> store::Result<Look> {
    let jobs = store.jobs()?.iter().map(|j| (j.id, j.state)).collect();
    let paused = enabled
        .repositories()
        .map(|r| stop::is_paused(data_dir, r))
        .collect();
    Ok((enabled.clone(), stop::is_stopped(data_dir), paused, jobs))
}

/// Runs passes until `stop`, or until the settings no longer allow it, which is the error. `wait` is called between
/// passes and returns early on a stop.
pub fn work(
    runner: &mut Runner,
    stop: &StopFlag,
    clock: &dyn Fn() -> i64,
    wait: &mut dyn FnMut(Duration),
    say: &mut dyn FnMut(&str),
) -> Result<(), String> {
    let data_dir = runner.data_dir.clone();
    let mut said = Said::default();
    let mut before = None;
    // One that cannot be opened at all, such as one from a newer version, ends it here.
    Store::open(&data_dir).map_err(|e| e.to_string())?;
    while !stop.is_stopped() {
        let enabled =
            settings::load(&data_dir).map_err(|why| format!("The runner is off: {why}."))?;
        runner.config = config(&enabled).map_err(|why| format!("The runner cannot run: {why}."))?;
        let pass = (|| -> store::Result<Vec<Note>> {
            let mut store = Store::open(&data_dir)?;
            let now = Some(look(&data_dir, &enabled, &store)?);
            // The feed only knows GitHub: what the owner approved, started again or resumed is looked at too.
            if before != now {
                runner.seen.clear();
            }
            let notes = runner.tick(&mut store, clock(), stop)?;
            before = Some(look(&data_dir, &enabled, &store)?);
            Ok(notes)
        })();
        match pass {
            Ok(notes) => said.tell(&notes, say),
            // Read again above, which says why.
            Err(store::Error::Off(_)) => continue,
            // Such as a database another program holds: the next pass tries again.
            Err(e) => said.tell(
                &[Note {
                    repository: String::new(),
                    job: None,
                    what: e.to_string(),
                }],
                say,
            ),
        }
        if !stop.is_stopped() {
            wait(PASS_EVERY);
        }
    }
    Ok(())
}

/// What was last said of each repository and job, so that a pass that finds the same says nothing.
#[derive(Default)]
struct Said(BTreeMap<(String, Option<i64>), Vec<String>>);

impl Said {
    fn tell(&mut self, notes: &[Note], say: &mut dyn FnMut(&str)) {
        let mut new: BTreeMap<_, Vec<String>> = BTreeMap::new();
        for n in notes {
            new.entry((n.repository.clone(), n.job))
                .or_default()
                .push(n.what.clone());
        }
        for (of, what) in new {
            if self.0.get(&of) == Some(&what) {
                continue;
            }
            for w in &what {
                let line = match &of {
                    (repo, Some(job)) => format!("{repo} job {job}: {w}"),
                    (repo, None) if repo.is_empty() => w.clone(),
                    (repo, None) => format!("{repo}: {w}"),
                };
                say(&line.replace(is_unsafe_to_show, "?"));
            }
            self.0.insert(of, what);
        }
    }
}

/// Raises the flag on Ctrl-C and on a request to end, instead of dying with an agent still at work.
pub fn stop_on_signal(flag: &StopFlag) {
    signals::install(flag);
}

mod signals {
    use super::StopFlag;
    use std::sync::OnceLock;

    static FLAG: OnceLock<StopFlag> = OnceLock::new();

    /// Only loads and stores of atomics, which a signal handler may do.
    fn raise() {
        if let Some(flag) = FLAG.get() {
            flag.stop();
        }
    }

    #[cfg(unix)]
    pub fn install(flag: &StopFlag) {
        extern "C" fn on_signal(_: libc::c_int) {
            raise();
        }
        let _ = FLAG.set(flag.clone());
        let handler = on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
        for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
            // SAFETY: the handler only touches atomics.
            unsafe { libc::signal(signal, handler) };
        }
    }

    #[cfg(windows)]
    pub fn install(flag: &StopFlag) {
        use windows_sys::Win32::System::Console::SetConsoleCtrlHandler;
        unsafe extern "system" fn on_event(_: u32) -> i32 {
            raise();
            1
        }
        let _ = FLAG.set(flag.clone());
        // SAFETY: the handler runs on a thread of its own and only touches atomics.
        unsafe { SetConsoleCtrlHandler(Some(on_event), 1) };
    }

    #[cfg(all(test, unix))]
    #[test]
    fn a_signal_raises_the_flag() {
        let flag = StopFlag::default();
        install(&flag);
        // SAFETY: the handler for it was installed just now.
        unsafe { libc::raise(libc::SIGTERM) };
        assert!(flag.is_stopped());
    }
}
