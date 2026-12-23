//! How often a project is looked at (docs/specs/always-on.md, "How often it looks").

use std::time::Duration;

const DAY: i64 = 86_400;
/// A project that changed keeps the fast pace this long.
pub const LIVELY: Duration = Duration::from_secs(10 * 60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pace {
    /// An open pull request, on screen, or changed a moment ago.
    Motion,
    Quiet,
    /// Nothing for 14 days.
    Still,
}

pub struct Facts {
    pub open_pulls: bool,
    /// A session or an unfinished runner job.
    pub worked_on: bool,
    pub on_screen: bool,
    /// Time since the watcher saw it change; `None` when it has not.
    pub since_change: Option<Duration>,
    pub last_commit_ts: i64,
    /// Unix time, in seconds.
    pub now: i64,
}

pub fn pace(f: &Facts) -> Pace {
    if f.on_screen || f.open_pulls || f.worked_on || f.since_change.is_some_and(|d| d < LIVELY) {
        Pace::Motion
    } else if f.since_change.is_some() || f.now - f.last_commit_ts < 14 * DAY {
        Pace::Quiet
    } else {
        Pace::Still
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Every {
    pub motion: Duration,
    pub quiet: Duration,
    pub still: Duration,
}

impl Every {
    pub fn at(&self, pace: Pace) -> Duration {
        match pace {
            Pace::Motion => self.motion,
            Pace::Quiet => self.quiet,
            Pace::Still => self.still,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Times {
    /// The look at git's own files, for every project: it starts no program.
    pub peek: Duration,
    pub local: Every,
    pub github: Every,
    /// A search of the folder for new and removed projects.
    pub discover: Duration,
    /// The list of sessions, and the runner's jobs.
    pub work: Duration,
    /// The limit of one git query of a look.
    pub query_secs: u64,
}

impl Default for Times {
    fn default() -> Self {
        let s = Duration::from_secs;
        Times {
            peek: s(5),
            local: Every {
                motion: s(5),
                quiet: s(30),
                still: s(5 * 60),
            },
            github: Every {
                motion: s(60),
                quiet: s(5 * 60),
                still: s(30 * 60),
            },
            discover: s(60),
            work: s(15),
            query_secs: 10,
        }
    }
}

/// The wait after `failures` in a row: twice as long each time, up to the longest one.
pub fn after_failures(every: Duration, failures: u32, longest: Duration) -> Duration {
    every
        .saturating_mul(1 << failures.min(10))
        .min(longest.max(every))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> Facts {
        Facts {
            open_pulls: false,
            worked_on: false,
            on_screen: false,
            since_change: None,
            last_commit_ts: 99 * DAY,
            now: 100 * DAY,
        }
    }

    #[test]
    fn what_is_in_motion_is_looked_at_most() {
        assert_eq!(pace(&facts()), Pace::Quiet);
        for f in [
            Facts {
                open_pulls: true,
                ..facts()
            },
            Facts {
                worked_on: true,
                last_commit_ts: 0,
                ..facts()
            },
            Facts {
                on_screen: true,
                last_commit_ts: 0,
                ..facts()
            },
            Facts {
                since_change: Some(Duration::from_secs(5)),
                last_commit_ts: 0,
                ..facts()
            },
        ] {
            assert_eq!(pace(&f), Pace::Motion);
        }
    }

    #[test]
    fn a_project_slows_down_after_a_change_and_after_two_weeks() {
        let old = Facts {
            last_commit_ts: 86 * DAY,
            ..facts()
        };
        assert_eq!(pace(&old), Pace::Still);
        // edits that are not committed count: the watcher saw them
        let edited = Facts {
            since_change: Some(LIVELY),
            ..old
        };
        assert_eq!(pace(&edited), Pace::Quiet);
    }

    #[test]
    fn failures_slow_it_down_to_a_limit() {
        let s = Duration::from_secs;
        assert_eq!(after_failures(s(60), 0, s(1800)), s(60));
        assert_eq!(after_failures(s(60), 2, s(1800)), s(240));
        assert_eq!(after_failures(s(60), 40, s(1800)), s(1800));
        assert_eq!(after_failures(s(3600), 3, s(1800)), s(3600));
    }
}
