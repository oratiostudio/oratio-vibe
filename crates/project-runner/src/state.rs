//! The job state machine: a pure function of the job's facts and an event, as in section 4.2 of the
//! lead runner spec. No processes, no network, no database.

/// Attempts after which a failed job is no longer queued again without the owner.
pub const MAX_ATTEMPTS: u32 = 2;

macro_rules! coded {
    ($(#[$m:meta])* $name:ident { $($v:ident => $s:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum $name { $($v),+ }
        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$v),+];
            /// The fixed text stored in the database.
            pub fn code(self) -> &'static str {
                match self { $($name::$v => $s),+ }
            }
            pub fn parse(s: &str) -> Option<$name> {
                Self::ALL.iter().copied().find(|v| v.code() == s)
            }
        }
    };
}

coded!(State {
    Queued => "queued",
    Launching => "launching",
    Building => "building",
    PrOpen => "PR open",
    ChecksRunning => "checks running",
    InReview => "in review",
    Merged => "merged",
    Done => "done",
    Parked => "parked",
    Blocked => "blocked",
    NeedsDecision => "needs decision",
    Failed => "failed",
});

coded!(
    /// Why an attempt ended without a usable result. A code, so no text from an agent is ever stored.
    FailReason {
        SetupError => "setup error",
        AgentError => "agent error",
        ChecksFailed => "checks failed",
        RunnerStopped => "runner stopped",
    }
);

coded!(
    /// Why only the owner can continue.
    DecisionReason {
        LimitHit => "limit hit",
        RepeatedFailure => "repeated failure",
        CannotContinue => "cannot continue",
    }
);

impl State {
    /// The word the exported ledger uses for this state.
    pub fn ledger_word(self) -> &'static str {
        match self {
            State::Queued => "queued",
            State::Launching | State::Building => "building",
            State::PrOpen | State::ChecksRunning | State::InReview => "in review",
            State::Merged | State::Done => "merged",
            State::Parked => "parked",
            State::Blocked | State::Failed => "blocked",
            State::NeedsDecision => "needs decision",
        }
    }

    /// States in which nothing goes on until the job is queued again.
    pub fn is_stopped(self) -> bool {
        matches!(
            self,
            State::Parked | State::Blocked | State::NeedsDecision | State::Failed
        )
    }

    /// States in which a job holds its repository's run lock, once it was launched.
    pub fn is_running(self) -> bool {
        matches!(
            self,
            State::Launching
                | State::Building
                | State::PrOpen
                | State::ChecksRunning
                | State::InReview
                | State::Merged
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Launch,
    AgentStarted,
    PrOpened {
        number: u32,
    },
    /// GitHub shows a pull request for the job that was never recorded: the runner stopped between
    /// opening it and writing that down.
    PrFound {
        number: u32,
    },
    ChecksStarted,
    ReviewReady,
    /// A failing check or a review comment from the owner starts a further agent turn.
    FixRequested,
    Merged,
    ClosedUnmerged,
    DefaultGreen,
    DefaultRed,
    /// A required check that only runs on pull requests failed on the head that was merged.
    MergedCheckRed,
    Fail(FailReason),
    NeedsDecision(DecisionReason),
    Park,
    Block,
    Requeue,
}

impl Event {
    pub fn code(self) -> &'static str {
        match self {
            Event::Launch => "launch",
            Event::AgentStarted => "agent started",
            Event::PrOpened { .. } => "pull request opened",
            Event::PrFound { .. } => "pull request found",
            Event::ChecksStarted => "checks started",
            Event::ReviewReady => "ready for review",
            Event::FixRequested => "fix requested",
            Event::Merged => "merged",
            Event::ClosedUnmerged => "closed unmerged",
            Event::DefaultGreen => "default branch green",
            Event::DefaultRed => "default branch red",
            Event::MergedCheckRed => "merged check red",
            Event::Fail(_) => "failed",
            Event::NeedsDecision(_) => "needs decision",
            Event::Park => "park",
            Event::Block => "block",
            Event::Requeue => "requeue",
        }
    }

    pub fn reason(self) -> Option<&'static str> {
        match self {
            Event::Fail(r) => Some(r.code()),
            Event::NeedsDecision(r) => Some(r.code()),
            _ => None,
        }
    }

    /// Events after which an agent would be running, so the runner must still be enabled.
    pub fn starts_an_agent(self) -> bool {
        matches!(self, Event::Launch | Event::FixRequested)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PullRequest {
    pub number: u32,
    /// Closed without a merge. It can still be reopened and merged.
    pub closed: bool,
}

/// What the transition depends on, besides the event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Facts {
    pub state: State,
    /// Launches so far.
    pub attempts: u32,
    pub pr: Option<PullRequest>,
    /// A merge of the pull request has been observed.
    pub merged: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Illegal {
    pub from: State,
    pub event: Event,
}

impl std::fmt::Display for Illegal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "a job that is {} cannot take the event \"{}\"",
            self.from.code(),
            self.event.code()
        )
    }
}

/// The state after `event`, or an error if the spec does not allow it.
pub fn next(job: &Facts, event: Event) -> Result<State, Illegal> {
    use State as S;
    let s = job.state;
    let unmerged = !job.merged;
    let open_pr = job.pr.is_some_and(|p| !p.closed);
    let to = match event {
        Event::Launch => (s == S::Queued).then_some(S::Launching),
        Event::AgentStarted => (s == S::Launching).then_some(S::Building),
        // A later attempt may open a new pull request only after the recorded one was closed.
        Event::PrOpened { number } => (s == S::Building
            && number > 0
            && job.pr.is_none_or(|p| p.closed || p.number == number))
        .then_some(S::PrOpen),
        // Only a job that was launched can have one. A job that was building now waits on it; any
        // other keeps its state and follows the pull request from there.
        Event::PrFound { number } => (unmerged
            && job.attempts > 0
            && number > 0
            && job.pr.is_none_or(|p| p.closed && p.number != number)
            && !matches!(s, S::Merged | S::Done))
        .then_some(if s == S::Building { S::PrOpen } else { s }),
        Event::ChecksStarted => (s == S::PrOpen && open_pr).then_some(S::ChecksRunning),
        Event::ReviewReady => {
            (matches!(s, S::PrOpen | S::ChecksRunning) && open_pr).then_some(S::InReview)
        }
        Event::FixRequested => {
            (matches!(s, S::ChecksRunning | S::InReview) && open_pr).then_some(S::Building)
        }
        // A recorded pull request is followed in every state but `done`.
        Event::Merged => (job.pr.is_some() && unmerged && s != S::Done).then_some(S::Merged),
        // On a job that already needs a decision this only records that the pull request is closed.
        Event::ClosedUnmerged => (open_pr && unmerged && s != S::Done).then_some(S::NeedsDecision),
        Event::DefaultGreen => {
            (s == S::Merged || (s == S::NeedsDecision && job.merged)).then_some(S::Done)
        }
        Event::DefaultRed | Event::MergedCheckRed => (s == S::Merged).then_some(S::NeedsDecision),
        Event::Fail(_) => {
            matches!(s, S::Launching | S::Building | S::ChecksRunning).then_some(S::Failed)
        }
        Event::NeedsDecision(_) => (unmerged
            && !matches!(s, S::Done | S::Merged | S::NeedsDecision))
        .then_some(S::NeedsDecision),
        Event::Park => {
            (unmerged && !matches!(s, S::Done | S::Merged | S::Parked)).then_some(S::Parked)
        }
        Event::Block => (s == S::Queued).then_some(S::Blocked),
        // Merged work is never queued again.
        Event::Requeue => (unmerged
            && (matches!(s, S::Parked | S::Blocked | S::NeedsDecision)
                || (s == S::Failed && job.attempts < MAX_ATTEMPTS)))
            .then_some(S::Queued),
    };
    to.ok_or(Illegal { from: s, event })
}

/// What an agent turn is for. Its code is stored, so a code never changes its meaning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnStep {
    /// The first turn of an attempt.
    Build,
    /// A further turn for a failed required check.
    FixChecks,
    /// A further turn for the review comments of the account the owner named.
    FixReview,
}

impl TurnStep {
    pub const ALL: [TurnStep; 3] = [TurnStep::Build, TurnStep::FixChecks, TurnStep::FixReview];

    pub fn code(self) -> &'static str {
        match self {
            TurnStep::Build => "build",
            TurnStep::FixChecks => "fix checks",
            TurnStep::FixReview => "fix review",
        }
    }

    pub fn from_code(code: &str) -> Option<TurnStep> {
        TurnStep::ALL.into_iter().find(|s| s.code() == code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use State as S;

    fn events() -> Vec<Event> {
        vec![
            Event::Launch,
            Event::AgentStarted,
            Event::PrOpened { number: 7 },
            Event::PrFound { number: 7 },
            Event::ChecksStarted,
            Event::ReviewReady,
            Event::FixRequested,
            Event::Merged,
            Event::ClosedUnmerged,
            Event::DefaultGreen,
            Event::DefaultRed,
            Event::MergedCheckRed,
            Event::Fail(FailReason::AgentError),
            Event::NeedsDecision(DecisionReason::LimitHit),
            Event::Park,
            Event::Block,
            Event::Requeue,
        ]
    }

    fn check(pr: Option<PullRequest>, merged: bool, attempts: u32, table: &[(S, Event, S)]) {
        let expected: BTreeMap<(&str, &str), S> = table
            .iter()
            .map(|(f, e, t)| ((f.code(), e.code()), *t))
            .collect();
        for &state in State::ALL {
            for event in events() {
                let got = next(
                    &Facts {
                        state,
                        attempts,
                        pr,
                        merged,
                    },
                    event,
                );
                match expected.get(&(state.code(), event.code())) {
                    Some(to) => assert_eq!(
                        got,
                        Ok(*to),
                        "{state:?} + {event:?} (pr {pr:?}, merged {merged})"
                    ),
                    None => assert_eq!(
                        got,
                        Err(Illegal { from: state, event }),
                        "{state:?} + {event:?} (pr {pr:?}, merged {merged})"
                    ),
                }
            }
        }
    }

    /// Every row that needs no pull request.
    fn base() -> Vec<(S, Event, S)> {
        let limit = Event::NeedsDecision(DecisionReason::LimitHit);
        let fail = Event::Fail(FailReason::AgentError);
        let mut t = vec![
            (S::Queued, Event::Launch, S::Launching),
            (S::Queued, Event::Block, S::Blocked),
            (S::Launching, Event::AgentStarted, S::Building),
            (S::Launching, fail, S::Failed),
            (S::Building, Event::PrOpened { number: 7 }, S::PrOpen),
            (S::Building, fail, S::Failed),
            (S::ChecksRunning, fail, S::Failed),
            (S::Merged, Event::DefaultGreen, S::Done),
            (S::Merged, Event::DefaultRed, S::NeedsDecision),
            (S::Merged, Event::MergedCheckRed, S::NeedsDecision),
            (S::Parked, Event::Requeue, S::Queued),
            (S::Blocked, Event::Requeue, S::Queued),
            (S::NeedsDecision, Event::Requeue, S::Queued),
            (S::Failed, Event::Requeue, S::Queued),
        ];
        for from in [
            S::Queued,
            S::Launching,
            S::Building,
            S::PrOpen,
            S::ChecksRunning,
            S::InReview,
            S::Blocked,
            S::Failed,
        ] {
            t.push((from, limit, S::NeedsDecision));
            t.push((from, Event::Park, S::Parked));
        }
        t.push((S::Parked, limit, S::NeedsDecision));
        t.push((S::NeedsDecision, Event::Park, S::Parked));
        t
    }

    /// The rows for a pull request found late, which need no open one recorded.
    fn found() -> Vec<(S, Event, S)> {
        let e = Event::PrFound { number: 7 };
        let mut t = vec![(S::Building, e, S::PrOpen)];
        for s in [
            S::Queued,
            S::Launching,
            S::PrOpen,
            S::ChecksRunning,
            S::InReview,
            S::Parked,
            S::Blocked,
            S::NeedsDecision,
            S::Failed,
        ] {
            t.push((s, e, s));
        }
        t
    }

    #[test]
    fn every_transition_without_a_pull_request() {
        let mut t = base();
        t.extend(found());
        check(None, false, 1, &t);
        // A job that was never launched has no pull request to find.
        check(None, false, 0, &base());
    }

    #[test]
    fn every_transition_with_an_open_pull_request() {
        let mut t = base();
        t.extend([
            (S::PrOpen, Event::ChecksStarted, S::ChecksRunning),
            (S::PrOpen, Event::ReviewReady, S::InReview),
            (S::ChecksRunning, Event::ReviewReady, S::InReview),
            (S::ChecksRunning, Event::FixRequested, S::Building),
            (S::InReview, Event::FixRequested, S::Building),
        ]);
        for &from in State::ALL.iter().filter(|s| !matches!(s, S::Done)) {
            t.push((from, Event::Merged, S::Merged));
            t.push((from, Event::ClosedUnmerged, S::NeedsDecision));
        }
        check(
            Some(PullRequest {
                number: 7,
                closed: false,
            }),
            false,
            1,
            &t,
        );
    }

    #[test]
    fn a_closed_pull_request_can_only_be_merged_or_replaced() {
        let mut t = base();
        // Number 7 replaces the closed number 3.
        t.extend(found());
        for &from in State::ALL.iter().filter(|s| !matches!(s, S::Done)) {
            t.push((from, Event::Merged, S::Merged));
        }
        check(
            Some(PullRequest {
                number: 3,
                closed: true,
            }),
            false,
            1,
            &t,
        );
    }

    #[test]
    fn a_found_pull_request_must_be_new_and_unmerged() {
        let f = Facts {
            state: S::Failed,
            attempts: 1,
            pr: Some(PullRequest {
                number: 3,
                closed: true,
            }),
            merged: false,
        };
        // The closed pull request that is already recorded must not come back as open.
        assert!(next(&f, Event::PrFound { number: 3 }).is_err());
        let none = Facts { pr: None, ..f };
        assert!(next(&none, Event::PrFound { number: 0 }).is_err());
        let merged = Facts {
            merged: true,
            ..none
        };
        assert!(next(&merged, Event::PrFound { number: 7 }).is_err());
    }

    #[test]
    fn another_number_cannot_replace_an_open_pull_request() {
        let f = Facts {
            state: S::Building,
            attempts: 1,
            pr: Some(PullRequest {
                number: 7,
                closed: false,
            }),
            merged: false,
        };
        assert!(next(&f, Event::PrOpened { number: 8 }).is_err());
        assert!(next(&Facts { pr: None, ..f }, Event::PrOpened { number: 0 }).is_err());
    }

    #[test]
    fn a_merged_job_only_moves_towards_done() {
        check(
            Some(PullRequest {
                number: 7,
                closed: false,
            }),
            true,
            1,
            &[
                (S::Queued, Event::Launch, S::Launching),
                (S::Queued, Event::Block, S::Blocked),
                (S::Launching, Event::AgentStarted, S::Building),
                (S::Launching, Event::Fail(FailReason::AgentError), S::Failed),
                (S::Building, Event::PrOpened { number: 7 }, S::PrOpen),
                (S::Building, Event::Fail(FailReason::AgentError), S::Failed),
                (
                    S::ChecksRunning,
                    Event::Fail(FailReason::AgentError),
                    S::Failed,
                ),
                (S::PrOpen, Event::ChecksStarted, S::ChecksRunning),
                (S::PrOpen, Event::ReviewReady, S::InReview),
                (S::ChecksRunning, Event::ReviewReady, S::InReview),
                (S::ChecksRunning, Event::FixRequested, S::Building),
                (S::InReview, Event::FixRequested, S::Building),
                (S::Merged, Event::DefaultGreen, S::Done),
                (S::Merged, Event::DefaultRed, S::NeedsDecision),
                (S::Merged, Event::MergedCheckRed, S::NeedsDecision),
                (S::NeedsDecision, Event::DefaultGreen, S::Done),
            ],
        );
    }

    #[test]
    fn a_job_is_queued_again_once() {
        let f = Facts {
            state: S::Failed,
            attempts: MAX_ATTEMPTS,
            pr: None,
            merged: false,
        };
        assert!(next(&f, Event::Requeue).is_err());
        assert_eq!(
            next(&f, Event::NeedsDecision(DecisionReason::RepeatedFailure)),
            Ok(S::NeedsDecision)
        );
        assert_eq!(
            next(
                &Facts {
                    state: S::NeedsDecision,
                    ..f
                },
                Event::Requeue
            ),
            Ok(S::Queued)
        );
    }

    #[test]
    fn codes_round_trip() {
        for &s in State::ALL {
            assert_eq!(State::parse(s.code()), Some(s));
        }
        assert_eq!(State::ALL.len(), 12);
        assert_eq!(State::parse("running"), None);
    }
}
