//! One agent turn of a job, held to the job's [`limits`](crate::limits) and the owner's global
//! [`stop`](crate::stop) (lead runner spec, phase C5). Every turn goes through [`run_turn`]; an adapter
//! called directly is held to neither.
//!
//! - Before the turn: the global stop, the settings, the approval, what the job has already used, and
//!   whether the adapter can be held to the limits at all.
//! - During it: tokens, turns and estimated dollars are checked on every event; time, the stop file and
//!   the settings every [`POLL`]. Counters are written as they arrive, so a restart does not lose them.
//! - After it: a job over a limit becomes `needs decision`; a stopped one is `parked`.
//!
//! Usage arrives after it has been spent, so a limit can be overshot by about one model message. An
//! adapter without [`live usage`](crate::adapter::Capabilities) can overshoot by a whole turn: only
//! the time limit, the turn count and the stop act while it runs.

use crate::adapter::{Adapter, AgentEvent, JobSpec, Outcome, Report, StopFlag, Tokens};
use crate::limits::{micros, Limit, Spent};
use crate::settings;
use crate::state::{DecisionReason, Event, State};
use crate::stop;
use crate::store::{self, Store};
use project_core::prices::{self, PriceTable};
use std::path::Path;
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant};

/// How often the stop file, the settings and the clock are looked at during a turn.
const POLL: Duration = Duration::from_millis(100);
/// How often elapsed time and the heartbeat are written when nothing happens.
const WRITE_EVERY: Duration = Duration::from_secs(1);

/// How a turn ended.
#[derive(Debug, Clone, PartialEq)]
pub enum TurnEnd {
    /// Within its limits. The report says whether the agent succeeded; the caller moves the job on.
    Finished(Report),
    /// The job now needs the owner's decision. `None` when no turn was started.
    LimitHit(Limit, Option<Report>),
    /// The global stop, or the runner being turned off: the job is now parked.
    Stopped(Option<Report>),
    /// Someone else moved the job on or took it over. The turn was ended and the job left as it is.
    Superseded(Option<Report>),
}

#[derive(Debug)]
pub enum Error {
    Store(store::Error),
    /// The agent could not be started. What becomes of the job is the caller's to say.
    Adapter(crate::adapter::Error),
    /// The adapter cannot report what a limit needs.
    CannotEnforce(&'static str),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Store(e) => e.fmt(f),
            Error::Adapter(e) => e.fmt(f),
            Error::CannotEnforce(why) => write!(f, "the job's limits cannot be enforced: {why}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<store::Error> for Error {
    fn from(e: store::Error) -> Self {
        Error::Store(e)
    }
}

/// Why the runner ended a turn. The first reason counts.
#[derive(Debug, Clone, Copy)]
enum Why {
    Limit(Limit),
    Stopped,
    /// The job is no longer this process's, or its figures cannot be written.
    Lost,
}

struct StopOnDrop<'a>(&'a StopFlag);

impl Drop for StopOnDrop<'_> {
    fn drop(&mut self) {
        self.0.stop();
    }
}

/// The global stop, or the runner turned off for this repository. Looked at again before every step that
/// reaches outside the runner.
pub(crate) fn halted(data_dir: &Path, repository: &str) -> bool {
    stop::is_stopped(data_dir) || !settings::load(data_dir).is_ok_and(|s| s.allows(repository))
}

/// The owner's current price table, if it prices tokens at all.
fn price_table(data_dir: &Path) -> Option<PriceTable> {
    let one = Tokens {
        input: 1_000_000,
        output: 1_000_000,
        cache_creation: 1_000_000,
        cache_read: 1_000_000,
    };
    prices::current(&prices::load_history(data_dir))
        .filter(|p| one.estimate_usd(p) > 0.0)
        .cloned()
}

/// A turn's tokens at the price table, or nothing without one. A turn is charged at least this, on top
/// of the turns before it.
fn charge(tokens: &Tokens, prices: Option<&PriceTable>) -> u64 {
    prices.map_or(0, |p| micros(tokens.estimate_usd(p)))
}

/// What a turn has used and what of it is written down.
#[derive(Default)]
struct Tally {
    seen: Spent,
    written: Spent,
}

impl Tally {
    /// What is not written yet. The counters only grow.
    fn unwritten(&self) -> Spent {
        let (s, w) = (self.seen, self.written);
        Spent {
            tokens: Tokens {
                input: s.tokens.input.saturating_sub(w.tokens.input),
                output: s.tokens.output.saturating_sub(w.tokens.output),
                cache_creation: s
                    .tokens
                    .cache_creation
                    .saturating_sub(w.tokens.cache_creation),
                cache_read: s.tokens.cache_read.saturating_sub(w.tokens.cache_read),
            },
            turns: s.turns.saturating_sub(w.turns),
            duration: s.duration.saturating_sub(w.duration),
            charged_usd_micros: s.charged_usd_micros.saturating_sub(w.charged_usd_micros),
            unpriced_turns: s.unpriced_turns - w.unpriced_turns,
        }
    }

    fn write(&mut self, store: &mut Store, run: i64, now: i64) -> store::Result<()> {
        store.add_usage(run, &self.unwritten(), now)?;
        // Times are stored in whole milliseconds: carry the rest over.
        let mut written = self.seen;
        written.duration = Duration::from_millis(self.seen.duration.as_millis() as u64);
        self.written = written;
        Ok(())
    }
}

fn plus(a: Spent, b: Spent) -> Spent {
    Spent {
        tokens: Tokens {
            input: a.tokens.input.saturating_add(b.tokens.input),
            output: a.tokens.output.saturating_add(b.tokens.output),
            cache_creation: a
                .tokens
                .cache_creation
                .saturating_add(b.tokens.cache_creation),
            cache_read: a.tokens.cache_read.saturating_add(b.tokens.cache_read),
        },
        turns: a.turns.saturating_add(b.turns),
        duration: a.duration.saturating_add(b.duration),
        charged_usd_micros: a.charged_usd_micros.saturating_add(b.charged_usd_micros),
        unpriced_turns: a.unpriced_turns + b.unpriced_turns,
    }
}

/// Moves the job on for a limit or the stop. If it has moved on by itself, it is left alone.
fn settle_job(store: &mut Store, job_id: i64, event: Event, now: i64) -> Result<bool, Error> {
    match store.apply(job_id, event, now) {
        Ok(_) => Ok(true),
        Err(store::Error::Illegal(_) | store::Error::NotHolder) => Ok(false),
        Err(e) => Err(e.into()),
    }
}

fn limit_hit(
    store: &mut Store,
    job_id: i64,
    limit: Limit,
    report: Option<Report>,
    now: i64,
) -> Result<TurnEnd, Error> {
    let event = Event::NeedsDecision(DecisionReason::LimitHit);
    Ok(if settle_job(store, job_id, event, now)? {
        TurnEnd::LimitHit(limit, report)
    } else {
        TurnEnd::Superseded(report)
    })
}

fn stopped(
    store: &mut Store,
    job_id: i64,
    report: Option<Report>,
    now: i64,
) -> Result<TurnEnd, Error> {
    Ok(if settle_job(store, job_id, Event::Park, now)? {
        TurnEnd::Stopped(report)
    } else {
        TurnEnd::Superseded(report)
    })
}

/// Runs one turn of a job that [`Store::launch`] or [`Store::request_fix`] just started in this
/// process. The turn's time and dollar ceilings are lowered to what the job has left. `cancel` is the
/// caller's own stop, treated as the global one. Events are handed to `sink`; `now` is the clock the
/// store's records use.
pub fn run_turn<A: Adapter + Sync + ?Sized>(
    store: &mut Store,
    job_id: i64,
    adapter: &A,
    mut spec: JobSpec,
    cancel: &StopFlag,
    sink: &mut dyn FnMut(&AgentEvent),
    now: &dyn Fn() -> i64,
) -> Result<TurnEnd, Error> {
    let job = store.job(job_id)?;
    if !matches!(job.state, State::Launching | State::Building) {
        return Err(Error::Store(store::Error::Invalid("job state for a turn")));
    }
    let run = store.held_run(job_id)?;
    let data_dir = store.data_dir().to_path_buf();
    if cancel.is_stopped() || halted(&data_dir, &job.repository) {
        return stopped(store, job_id, None, now());
    }
    if !store.approval_matches(
        job_id,
        &spec.tracker_file,
        &spec.item_text,
        spec.lead_prompt.as_bytes(),
    )? {
        return Err(Error::Store(store::Error::ApprovalChanged));
    }
    let limits = settings::load(&data_dir)
        .map_err(|why| Error::Store(store::Error::Off(why)))?
        .limits();
    let prices = price_table(&data_dir);
    let can = adapter.capabilities();
    if !can.usage {
        return Err(Error::CannotEnforce("the agent does not report its usage"));
    }
    if !can.dollar_limit && prices.is_none() {
        return Err(Error::CannotEnforce(
            "the agent takes no dollar limit and there is no price table",
        ));
    }
    let before = store.spent(job_id)?;
    let left = match limits.remaining(&before, prices.as_ref()) {
        Ok(left) => left,
        Err(limit) => return limit_hit(store, job_id, limit, None, now()),
    };
    let time_bound = left.time <= spec.timeouts.wall;
    spec.timeouts.wall = spec.timeouts.wall.min(left.time);
    // Rounded down to whole cents.
    let usd = (left.usd_micros / 10_000) as f64 / 100.0;
    spec.max_usd = can
        .dollar_limit
        .then(|| spec.max_usd.map_or(usd, |m| m.min(usd)));

    // Unpriced until the turn says what it cost, so a runner that dies here leaves it unknown.
    let mut tally = Tally::default();
    tally.seen.unpriced_turns = 1;
    tally.write(store, run, now())?;
    let turn_id = store.begin_turn(run, spec.step, adapter.name(), now())?;

    let why: OnceLock<Why> = OnceLock::new();
    let stop_flag = StopFlag::default();
    let end = |reason: Why| {
        let _ = why.set(reason);
        stop_flag.stop();
    };
    let mut state = job.state;
    let mut failed: Option<store::Error> = None;
    let started = Instant::now();
    let result = thread::scope(|scope| {
        // A panic in `sink` must not leave the agent running while the scope waits for it.
        let _guard = StopOnDrop(&stop_flag);
        let (send, events) = channel();
        let turn = scope.spawn({
            let (spec, stop_flag, end, prices) = (&spec, &stop_flag, &end, prices.as_ref());
            move || {
                let mut turns = 0;
                let mut tokens = Tokens::default();
                adapter.run(spec, stop_flag, &mut |event| {
                    match event {
                        AgentEvent::Usage(t) => tokens = *t,
                        AgentEvent::Turn(n) => turns = *n,
                        _ => {}
                    }
                    let this = Spent {
                        tokens,
                        turns,
                        charged_usd_micros: charge(&tokens, prices),
                        unpriced_turns: 1,
                        ..Default::default()
                    };
                    if let Some(limit) = limits.exceeded(&plus(before, this), prices) {
                        end(Why::Limit(limit));
                    }
                    let _ = send.send(event.clone());
                })
            }
        });
        let mut looked = Instant::now();
        let mut wrote = Instant::now();
        loop {
            let event = match events.recv_timeout(POLL) {
                Ok(e) => Some(e),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            };
            if looked.elapsed() >= POLL {
                looked = Instant::now();
                if started.elapsed() >= left.time {
                    end(Why::Limit(Limit::Minutes));
                } else if cancel.is_stopped() || halted(&data_dir, &job.repository) {
                    end(Why::Stopped);
                }
            }
            let due = wrote.elapsed() >= WRITE_EVERY;
            let changed = matches!(
                event,
                Some(AgentEvent::Usage(_) | AgentEvent::Turn(_) | AgentEvent::Started { .. })
            );
            let mut named = None;
            match &event {
                Some(AgentEvent::Usage(t)) => {
                    tally.seen.tokens = *t;
                    tally.seen.charged_usd_micros = charge(t, prices.as_ref());
                }
                Some(AgentEvent::Turn(n)) => tally.seen.turns = *n,
                Some(AgentEvent::Started { session_id, model }) => {
                    named = Some((session_id.clone(), model.clone()));
                }
                _ => {}
            }
            if failed.is_none() && (changed || due) {
                wrote = Instant::now();
                tally.seen.duration = started.elapsed();
                let written = (|| {
                    let at = now();
                    tally.write(store, run, at)?;
                    if let Some((id, model)) = &named {
                        store.set_session(run, id)?;
                        store.name_model(turn_id, model)?;
                        if state == State::Launching {
                            state = store.apply(job_id, Event::AgentStarted, at)?.state;
                        }
                    }
                    // Also how a job parked or taken over elsewhere is noticed.
                    store.heartbeat(job_id, at)
                })();
                if let Err(e) = written {
                    failed = Some(e);
                    end(Why::Lost);
                }
            }
            if let Some(event) = &event {
                sink(event);
            }
        }
        turn.join()
    });
    let report = match result {
        Ok(r) => r,
        Err(panic) => std::panic::resume_unwind(panic),
    };

    tally.seen.duration = started.elapsed();
    match &report {
        Ok(r) => {
            tally.seen.tokens = r.usage;
            tally.seen.turns = tally.seen.turns.max(r.turns);
            tally.seen.duration = tally.seen.duration.max(r.duration);
            tally.seen.charged_usd_micros = charge(&r.usage, prices.as_ref());
            if let Some(usd) = r.estimated_usd.filter(|u| u.is_finite() && *u >= 0.0) {
                tally.seen.charged_usd_micros = micros(usd).max(charge(&r.usage, prices.as_ref()));
                tally.seen.unpriced_turns = 0;
            }
        }
        // Nothing ran, so nothing was spent.
        Err(_) => {
            tally.seen.unpriced_turns = 0;
            store.forget_turn(turn_id)?;
        }
    }
    tally.write(store, run, now())?;
    if let Some(id) = report.as_ref().ok().and_then(|r| r.session_id.as_ref()) {
        store.set_session(run, id)?;
    }

    let at = now();
    match failed {
        // Whatever else ended the turn, the job is someone else's now.
        Some(store::Error::NotHolder | store::Error::Illegal(_)) => {
            return Ok(TurnEnd::Superseded(report.ok()));
        }
        Some(e) => return Err(e.into()),
        None => {}
    }
    let report = match report {
        Ok(r) => Some(r),
        // An adapter refuses to start once it is told to stop.
        Err(e) if why.get().is_none() => return Err(Error::Adapter(e)),
        Err(_) => None,
    };
    let total = plus(before, tally.seen);
    let limit = match why.get() {
        Some(Why::Limit(l)) => Some(*l),
        _ => limits.exceeded(&total, prices.as_ref()).or(
            // The agent's own ceiling, or a time limit that was the job's rather than the turn's.
            match report.as_ref().map(|r| r.outcome) {
                Some(Outcome::LimitHit) => Some(Limit::Dollars),
                Some(Outcome::TimedOut) if time_bound => Some(Limit::Minutes),
                _ => None,
            },
        ),
    };
    // An adapter that reports usage only at the end has none for a turn that never got there. What it
    // spent is unknown, not nothing, so the owner is asked before there is another turn. Only an agent
    // error with no work counted, such as a failed login, is taken to have spent nothing: any other
    // ending, success included, means the model ran or may have.
    let limit = limit.or_else(|| {
        let r = report.as_ref()?;
        let worked = r.turns > 0 || r.outcome != Outcome::AgentError;
        (!can.live_usage
            && !matches!(why.get(), Some(Why::Stopped))
            && r.usage == Tokens::default()
            && worked)
            .then_some(Limit::UnknownCost)
    });
    if let Some(limit) = limit {
        return limit_hit(store, job_id, limit, report, at);
    }
    match report {
        Some(r) if !cancel.is_stopped() && !halted(&data_dir, &job.repository) => {
            Ok(TurnEnd::Finished(r))
        }
        report => stopped(store, job_id, report, at),
    }
}
