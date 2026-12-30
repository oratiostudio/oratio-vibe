//! Job limits and the global stop, with a scripted agent. No process is started.

use project_runner::adapter::{
    Adapter, AgentEvent, Capabilities, Containment, Error as AdapterError, JobSpec, Outcome,
    Report, StopFlag, Timeouts, Tokens,
};
use project_runner::limits::Limit;
use project_runner::settings::settings_file;
use project_runner::state::{Event, State};
use project_runner::stop;
use project_runner::store::{Approval, Error as StoreError, Store};
use project_runner::supervise::{run_turn, Error, TurnEnd};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::thread::sleep;
use std::time::{Duration, Instant};

/// What the scripted agent does after sending its events.
#[derive(Clone, Copy, PartialEq)]
enum Then {
    End(Outcome),
    /// Wait to be stopped.
    Hang,
    FailToStart,
}

struct Agent {
    events: Vec<AgentEvent>,
    then: Then,
    usd: Option<f64>,
    duration: Duration,
    can: Capabilities,
    /// The wall and dollar ceilings each turn was given.
    given: Mutex<Vec<(Duration, Option<f64>)>>,
}

fn agent(events: Vec<AgentEvent>, then: Then) -> Agent {
    Agent {
        events,
        then,
        usd: Some(0.5),
        duration: Duration::ZERO,
        can: Capabilities {
            usage: true,
            live_usage: true,
            estimated_cost: true,
            dollar_limit: true,
            turn_limit: false,
            tool_allowlist: true,
            sandbox: false,
        },
        given: Mutex::default(),
    }
}

impl Adapter for Agent {
    fn name(&self) -> &'static str {
        "scripted"
    }
    fn capabilities(&self) -> Capabilities {
        self.can
    }
    fn containment(&self) -> Containment {
        Containment {
            sandbox: false,
            gaps: Vec::new(),
        }
    }
    fn run(
        &self,
        job: &JobSpec,
        stop: &StopFlag,
        sink: &mut dyn FnMut(&AgentEvent),
    ) -> Result<Report, AdapterError> {
        self.given
            .lock()
            .unwrap()
            .push((job.timeouts.wall, job.max_usd));
        if self.then == Then::FailToStart {
            return Err(AdapterError::Spawn("no".into()));
        }
        let (mut usage, mut turns, mut session_id) = (Tokens::default(), 0, None);
        let mut outcome = match self.then {
            Then::End(o) => o,
            _ => Outcome::Stopped,
        };
        for event in &self.events {
            if stop.is_stopped() {
                outcome = Outcome::Stopped;
                break;
            }
            match event {
                AgentEvent::Started { session_id: id, .. } => session_id = Some(id.clone()),
                AgentEvent::Usage(t) => usage = *t,
                AgentEvent::Turn(n) => turns = *n,
                AgentEvent::Step { .. } => {}
            }
            sink(event);
        }
        if self.then == Then::Hang {
            let began = Instant::now();
            while !stop.is_stopped() {
                assert!(began.elapsed() < Duration::from_secs(20), "never stopped");
                sleep(Duration::from_millis(10));
            }
            outcome = Outcome::Stopped;
        }
        let finished = matches!(self.then, Then::End(_)) && !stop.is_stopped();
        Ok(Report {
            outcome,
            session_id,
            usage,
            estimated_usd: self.usd.filter(|_| finished),
            duration: self.duration,
            turns,
            steps: 0,
            unread_lines: 0,
        })
    }
}

fn started() -> AgentEvent {
    AgentEvent::Started {
        session_id: "sess-1".into(),
        model: "fake".into(),
    }
}

fn used(input: u64) -> AgentEvent {
    AgentEvent::Usage(Tokens {
        input,
        cache_read: 1_000_000_000,
        ..Default::default()
    })
}

fn spec() -> JobSpec {
    JobSpec {
        worktree: PathBuf::new(),
        scratch: PathBuf::new(),
        item_id: "i1".into(),
        item_text: "one".into(),
        tracker_file: "ROADMAP.md".into(),
        lead_prompt: "prompt".into(),
        step: project_runner::state::TurnStep::Build,
        feedback: None,
        model: None,
        shell: true,
        allow_commands: Vec::new(),
        deny_read: Vec::new(),
        commit_name: "A".into(),
        commit_email: "a@example.invalid".into(),
        timeouts: Timeouts {
            wall: Duration::from_secs(36_000),
            idle: None,
            grace: Duration::from_secs(1),
        },
        max_usd: None,
        accept_not_contained: true,
    }
}

fn settings(dir: &Path, limits: &str) {
    fs::write(
        settings_file(dir),
        format!(r#"{{"enabled":true,"repositories":["o/a"],"limits":{limits}}}"#),
    )
    .unwrap();
}

/// A store with one launched job.
fn setup(limits: &str) -> (tempfile::TempDir, Store, i64) {
    let d = tempfile::tempdir().unwrap();
    settings(d.path(), limits);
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
                prompt: b"prompt",
            },
            1,
        )
        .unwrap();
    launch(&mut s, id).unwrap();
    (d, s, id)
}

fn launch(s: &mut Store, id: i64) -> Result<(), StoreError> {
    s.launch(id, "ROADMAP.md", "one", b"prompt", 2).map(drop)
}

fn turn(s: &mut Store, id: i64, agent: &Agent) -> Result<TurnEnd, Error> {
    run_turn(
        s,
        id,
        agent,
        spec(),
        &StopFlag::default(),
        &mut |_| {},
        &|| 3,
    )
}

/// A second turn of the same attempt, as for a failing check.
fn fix_turn(s: &mut Store, id: i64) {
    for e in [Event::PrOpened { number: 5 }, Event::ChecksStarted] {
        s.apply(id, e, 4).unwrap();
    }
    s.request_fix(id, "ROADMAP.md", "one", b"prompt", 4)
        .unwrap();
}

fn state(s: &Store, id: i64) -> State {
    s.job(id).unwrap().state
}

#[test]
fn a_turn_within_limits_is_counted_and_left_to_the_caller() {
    let (_d, mut s, id) = setup(r#"{"usd":2,"minutes":5}"#);
    let a = agent(
        vec![started(), AgentEvent::Turn(1), used(30)],
        Then::End(Outcome::Succeeded),
    );
    let end = turn(&mut s, id, &a).unwrap();
    assert!(matches!(end, TurnEnd::Finished(r) if r.outcome == Outcome::Succeeded));
    assert_eq!(state(&s, id), State::Building);
    let spent = s.spent(id).unwrap();
    assert_eq!((spent.tokens.input, spent.turns), (30, 1));
    assert_eq!(
        (spent.charged_usd_micros, spent.unpriced_turns),
        (500_000, 0)
    );

    // The fix turn gets only what is left, and adds to the same figures.
    fix_turn(&mut s, id);
    turn(&mut s, id, &a).unwrap();
    let given = a.given.lock().unwrap().clone();
    assert_eq!((given[0].1, given[1].1), (Some(2.0), Some(1.5)));
    assert!(given[0].0 == Duration::from_secs(300) && given[1].0 < given[0].0);
    let spent = s.spent(id).unwrap();
    assert_eq!((spent.tokens.input, spent.turns), (60, 2));
    assert_eq!(spent.charged_usd_micros, 1_000_000);
    // The ledger the app reads has the tokens of both turns, without the cache reads.
    let ledger = project_core::runner_ledger::read(_d.path(), "o/a")
        .unwrap()
        .unwrap();
    assert_eq!(
        (ledger.rows[0].tokens, ledger.rows[0].cost),
        (Some(60), None)
    );
    let turns = s.turns(id).unwrap();
    let kept: Vec<_> = turns
        .iter()
        .map(|t| (t.tool.as_str(), t.model.as_deref()))
        .collect();
    assert_eq!(kept, [("scripted", Some("fake")); 2]);
    let facts = s.facts().unwrap()[&id].clone();
    assert_eq!(facts.tool.as_deref(), Some("scripted"));
    assert_eq!(facts.model.as_deref(), Some("fake"));
}

#[test]
fn going_over_a_limit_ends_the_turn_and_asks_the_owner() {
    for (limits, events, limit) in [
        (r#"{"tokens":100}"#, vec![used(101)], Limit::Tokens),
        (r#"{"turns":2}"#, vec![AgentEvent::Turn(3)], Limit::Turns),
    ] {
        let (_d, mut s, id) = setup(limits);
        let mut events = events;
        events.insert(0, started());
        let end = turn(&mut s, id, &agent(events, Then::Hang)).unwrap();
        assert!(
            matches!(end, TurnEnd::LimitHit(l, Some(_)) if l == limit),
            "{end:?}"
        );
        assert_eq!(state(&s, id), State::NeedsDecision);
        assert_eq!(s.running().unwrap(), 0);
        let last = s.events(id).unwrap().pop().unwrap();
        assert_eq!(last.reason.as_deref(), Some("limit hit"));
    }
}

#[test]
fn a_spent_job_gets_no_further_turn_until_the_limit_is_raised() {
    let (d, mut s, id) = setup(r#"{"tokens":100}"#);
    let a = agent(vec![started(), used(100)], Then::End(Outcome::Succeeded));
    assert!(matches!(turn(&mut s, id, &a), Ok(TurnEnd::Finished(_))));
    fix_turn(&mut s, id);
    let end = turn(&mut s, id, &a).unwrap();
    assert_eq!(end, TurnEnd::LimitHit(Limit::Tokens, None));
    assert_eq!(a.given.lock().unwrap().len(), 1, "no second agent");

    // A new attempt does not start from zero.
    s.apply(id, Event::Requeue, 5).unwrap();
    launch(&mut s, id).unwrap();
    assert_eq!(
        turn(&mut s, id, &a).unwrap(),
        TurnEnd::LimitHit(Limit::Tokens, None)
    );
    settings(d.path(), r#"{"tokens":1000}"#);
    s.apply(id, Event::Requeue, 6).unwrap();
    launch(&mut s, id).unwrap();
    assert!(matches!(turn(&mut s, id, &a), Ok(TurnEnd::Finished(_))));
}

#[test]
fn dollars_come_from_the_price_table_or_the_agents_own_figure() {
    // The agent's figure, over the limit once it finishes.
    let (_d, mut s, id) = setup(r#"{"usd":0.25}"#);
    let a = agent(vec![started()], Then::End(Outcome::Succeeded));
    let end = turn(&mut s, id, &a).unwrap();
    assert!(
        matches!(end, TurnEnd::LimitHit(Limit::Dollars, Some(_))),
        "{end:?}"
    );

    // A price table stops it while it runs: 2000 tokens at 1000 dollars a million.
    let (d, mut s, id) = setup(r#"{"usd":1}"#);
    fs::write(
        d.path().join("prices.json"),
        r#"[{"version":1,"perMillionTokens":1000,"perHour":0,"updated":""}]"#,
    )
    .unwrap();
    let end = turn(&mut s, id, &agent(vec![used(2000)], Then::Hang)).unwrap();
    assert!(
        matches!(end, TurnEnd::LimitHit(Limit::Dollars, Some(_))),
        "{end:?}"
    );

    // The agent's own dollar ceiling.
    let (_d, mut s, id) = setup("{}");
    let end = turn(&mut s, id, &agent(vec![], Then::End(Outcome::LimitHit))).unwrap();
    assert!(
        matches!(end, TurnEnd::LimitHit(Limit::Dollars, _)),
        "{end:?}"
    );
}

#[test]
fn an_unknown_cost_blocks_further_turns_until_there_is_a_price_table() {
    let (d, mut s, id) = setup("{}");
    let mut a = agent(vec![started(), used(10)], Then::End(Outcome::Succeeded));
    a.usd = None;
    turn(&mut s, id, &a).unwrap();
    assert_eq!(s.spent(id).unwrap().unpriced_turns, 1);
    fix_turn(&mut s, id);
    assert_eq!(
        turn(&mut s, id, &a).unwrap(),
        TurnEnd::LimitHit(Limit::UnknownCost, None)
    );
    fs::write(
        d.path().join("prices.json"),
        r#"[{"version":1,"perMillionTokens":1,"perHour":0,"updated":""}]"#,
    )
    .unwrap();
    s.apply(id, Event::Requeue, 5).unwrap();
    launch(&mut s, id).unwrap();
    assert!(matches!(turn(&mut s, id, &a), Ok(TurnEnd::Finished(_))));
}

#[test]
fn time_is_limited_over_all_turns() {
    let (_d, mut s, id) = setup(r#"{"minutes":1}"#);
    let mut a = agent(vec![started()], Then::End(Outcome::Succeeded));
    a.duration = Duration::from_secs(60);
    assert!(matches!(turn(&mut s, id, &a), Ok(TurnEnd::Finished(_))));
    fix_turn(&mut s, id);
    assert_eq!(
        turn(&mut s, id, &a).unwrap(),
        TurnEnd::LimitHit(Limit::Minutes, None)
    );

    // A turn the adapter timed out on the job's ceiling, not its own.
    let (_d, mut s, id) = setup(r#"{"minutes":1}"#);
    let end = turn(&mut s, id, &agent(vec![], Then::End(Outcome::TimedOut))).unwrap();
    assert!(
        matches!(end, TurnEnd::LimitHit(Limit::Minutes, _)),
        "{end:?}"
    );
}

#[test]
fn a_limit_the_adapter_cannot_be_held_to_refuses_the_job() {
    let (_d, mut s, id) = setup("{}");
    let mut a = agent(vec![], Then::End(Outcome::Succeeded));
    a.can.usage = false;
    assert!(matches!(turn(&mut s, id, &a), Err(Error::CannotEnforce(_))));
    a.can.usage = true;
    a.can.dollar_limit = false;
    assert!(matches!(turn(&mut s, id, &a), Err(Error::CannotEnforce(_))));
    assert!(a.given.lock().unwrap().is_empty());
}

#[test]
fn a_turn_without_live_usage_that_never_reported_it_asks_the_owner() {
    // Cut off after some work: what it spent is unknown, not nothing.
    for (events, outcome) in [
        (vec![started(), AgentEvent::Turn(1)], Outcome::AgentError),
        (vec![started()], Outcome::Stalled),
        // No item was counted, but the model ran or may have.
        (vec![started()], Outcome::Succeeded),
        (vec![started()], Outcome::OutputTooLarge),
        (vec![started()], Outcome::Refused),
        (vec![started()], Outcome::Malformed),
    ] {
        let (_d, mut s, id) = setup("{}");
        let mut a = agent(events, Then::End(outcome));
        (a.can.live_usage, a.usd) = (false, None);
        a.can.dollar_limit = true;
        let end = turn(&mut s, id, &a).unwrap();
        assert!(
            matches!(end, TurnEnd::LimitHit(Limit::UnknownCost, Some(_))),
            "{end:?}"
        );
        assert_eq!(state(&s, id), State::NeedsDecision);
    }
    // A turn that reported its usage, or failed before doing anything, is left to the caller.
    for events in [vec![started(), used(10)], vec![started()]] {
        let (_d, mut s, id) = setup("{}");
        let mut a = agent(events, Then::End(Outcome::AgentError));
        a.can.live_usage = false;
        assert!(matches!(turn(&mut s, id, &a), Ok(TurnEnd::Finished(_))));
    }
}

#[test]
fn the_global_stop_ends_a_running_turn_and_starts_none() {
    let (d, mut s, id) = setup("{}");
    let dir = d.path().to_path_buf();
    let stopper = std::thread::spawn(move || {
        sleep(Duration::from_millis(300));
        stop::stop(&dir).unwrap();
    });
    let end = turn(&mut s, id, &agent(vec![started(), used(7)], Then::Hang)).unwrap();
    stopper.join().unwrap();
    assert!(matches!(end, TurnEnd::Stopped(Some(_))), "{end:?}");
    assert_eq!(state(&s, id), State::Parked);
    assert_eq!(s.spent(id).unwrap().tokens.input, 7);

    s.apply(id, Event::Requeue, 5).unwrap();
    assert!(matches!(launch(&mut s, id), Err(StoreError::Stopped)));
    assert_eq!(state(&s, id), State::Queued);
    stop::resume(d.path()).unwrap();
    launch(&mut s, id).unwrap();

    // Pressed between the launch and the turn.
    stop::stop(d.path()).unwrap();
    let a = agent(vec![], Then::End(Outcome::Succeeded));
    assert_eq!(turn(&mut s, id, &a).unwrap(), TurnEnd::Stopped(None));
    assert!(a.given.lock().unwrap().is_empty());
}

#[test]
fn the_global_stop_refuses_a_fix_turn() {
    let (d, mut s, id) = setup("{}");
    s.apply(id, Event::AgentStarted, 3).unwrap();
    for e in [Event::PrOpened { number: 5 }, Event::ChecksStarted] {
        s.apply(id, e, 4).unwrap();
    }
    stop::stop(d.path()).unwrap();
    assert!(matches!(
        s.request_fix(id, "ROADMAP.md", "one", b"prompt", 4),
        Err(StoreError::Stopped)
    ));
    assert_eq!(state(&s, id), State::ChecksRunning);
}

#[test]
fn turning_the_runner_off_stops_a_running_turn() {
    let (d, mut s, id) = setup("{}");
    let file = settings_file(d.path());
    let off = std::thread::spawn(move || {
        sleep(Duration::from_millis(300));
        fs::write(file, r#"{"enabled":false}"#).unwrap();
    });
    let end = turn(&mut s, id, &agent(vec![started()], Then::Hang)).unwrap();
    off.join().unwrap();
    assert!(matches!(end, TurnEnd::Stopped(_)), "{end:?}");
}

#[test]
fn a_panic_in_the_sink_stops_the_agent() {
    let (_d, mut s, id) = setup("{}");
    let a = agent(vec![started()], Then::Hang);
    let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        run_turn(
            &mut s,
            id,
            &a,
            spec(),
            &StopFlag::default(),
            &mut |_| panic!("sink"),
            &|| 3,
        )
    }));
    assert!(panicked.is_err());
}

#[test]
fn a_job_the_owner_parks_elsewhere_is_stopped_and_left_alone() {
    let (d, mut s, id) = setup("{}");
    // Opened before the turn writes: opening takes the write lock too (see the test below).
    let mut other = Store::open(d.path()).unwrap();
    let owner = std::thread::spawn(move || {
        sleep(Duration::from_millis(300));
        other.apply(id, Event::Park, 9).unwrap();
    });
    let end = turn(&mut s, id, &agent(vec![started(), used(7)], Then::Hang)).unwrap();
    owner.join().unwrap();
    assert!(matches!(end, TurnEnd::Superseded(_)), "{end:?}");
    assert_eq!(state(&s, id), State::Parked);
    assert_eq!(s.spent(id).unwrap().tokens.input, 7);
}

#[test]
fn counters_are_written_while_the_turn_runs_and_a_failed_start_costs_nothing() {
    let (d, mut s, id) = setup("{}");
    let dir = d.path().to_path_buf();
    // Another process looks during the turn, as a restarted runner would after a crash. It is opened
    // before the turn starts: `Store::open` takes the write lock, and on a slow disk the turn's first
    // writes can keep that lock taken for longer than SQLite waits for it.
    let other = Store::open_read_only(&dir).unwrap().unwrap();
    let looker = std::thread::spawn(move || {
        let began = Instant::now();
        let seen = loop {
            let spent = other.spent(id).unwrap();
            if spent.tokens.input == 7 {
                break spent;
            }
            assert!(began.elapsed() < Duration::from_secs(20), "{spent:?}");
            sleep(Duration::from_millis(20));
        };
        stop::stop(&dir).unwrap();
        seen
    });
    turn(&mut s, id, &agent(vec![started(), used(7)], Then::Hang)).unwrap();
    assert_eq!(looker.join().unwrap().unpriced_turns, 1);

    let (_d, mut s, id) = setup("{}");
    let end = turn(&mut s, id, &agent(vec![], Then::FailToStart));
    assert!(matches!(end, Err(Error::Adapter(_))));
    assert_eq!(s.spent(id).unwrap().unpriced_turns, 0);
    assert_eq!(state(&s, id), State::Launching);
    assert!(s.turns(id).unwrap().is_empty());
}

#[test]
fn a_running_turn_is_charged_on_top_of_what_earlier_turns_reported() {
    // 1000 dollars a million tokens, far less than the first turn's own figure says it cost.
    let (d, mut s, id) = setup(r#"{"usd":1}"#);
    fs::write(
        d.path().join("prices.json"),
        r#"[{"version":1,"perMillionTokens":1000,"perHour":0,"updated":""}]"#,
    )
    .unwrap();
    let mut first = agent(vec![started(), used(10)], Then::End(Outcome::Succeeded));
    first.usd = Some(0.8);
    assert!(matches!(turn(&mut s, id, &first), Ok(TurnEnd::Finished(_))));
    fix_turn(&mut s, id);
    // Half a dollar more, from an agent that takes no dollar limit of its own.
    let mut second = agent(vec![used(500)], Then::Hang);
    second.can.dollar_limit = false;
    let end = turn(&mut s, id, &second).unwrap();
    assert!(
        matches!(end, TurnEnd::LimitHit(Limit::Dollars, Some(_))),
        "{end:?}"
    );
    assert_eq!(s.spent(id).unwrap().charged_usd_micros, 1_300_000);
}

#[test]
fn a_job_parked_elsewhere_after_a_limit_fired_is_left_alone() {
    let (d, mut s, id) = setup(r#"{"tokens":100}"#);
    let a = agent(vec![started(), used(101)], Then::Hang);
    let mut park = |event: &AgentEvent| {
        if matches!(event, AgentEvent::Started { .. }) {
            Store::open(d.path())
                .unwrap()
                .apply(id, Event::Park, 9)
                .unwrap();
        }
    };
    let end = run_turn(
        &mut s,
        id,
        &a,
        spec(),
        &StopFlag::default(),
        &mut park,
        &|| 3,
    )
    .unwrap();
    assert!(matches!(end, TurnEnd::Superseded(_)), "{end:?}");
    assert_eq!(state(&s, id), State::Parked);
}
