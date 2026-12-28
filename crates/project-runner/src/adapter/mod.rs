//! Agent adapters (lead runner spec, section 4.4): run one job, stream what happens, stop it, and
//! report the session id, usage, estimated cost and duration.
//!
//! Only [`crate::merge_loop`] calls an adapter, through [`crate::supervise`], which enforces the job's
//! limits and the global stop (phase C5). `project-runner run` runs that loop.
//!
//! Events and reports carry tool names, file paths and numbers, never file contents, command output
//! or message text.

pub mod acp;
pub mod claude;
pub mod codex;
mod common;
pub mod fake;
pub(crate) mod process;
mod stream;

use crate::state::TurnStep;
pub use common::check_program;
pub(crate) use common::is_model;
pub(crate) use process::prepare as apart;
use project_core::prices::PriceTable;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// What one agent turn is started with.
#[derive(Debug, Clone)]
pub struct JobSpec {
    /// The job's own worktree. The agent starts here.
    pub worktree: PathBuf,
    /// A folder of the runner's, outside the worktree, for the job's isolated `gh` and git settings.
    pub scratch: PathBuf,
    pub item_id: String,
    /// The whole tracker row, and its acceptance check on a line of its own. It goes in as delimited data.
    pub item_text: String,
    /// The tracker file, relative to the repository root.
    pub tracker_file: String,
    /// The dev-lead prompt the owner approved.
    pub lead_prompt: String,
    /// What the turn is for.
    pub step: TurnStep,
    /// What a further turn is given: the failed checks with the end of their logs, or the owner's review comments. Untrusted text: goes in as delimited
    /// data, and is never stored.
    pub feedback: Option<String>,
    pub model: Option<String>,
    /// Whether the agent may have a shell, where the platform has a sandbox for one. Without it the agent
    /// reads and edits files and runs no command at all.
    pub shell: bool,
    /// Commands the agent may run besides the built-in git ones, such as `cargo test *`.
    pub allow_commands: Vec<String>,
    /// Folders and files the agent must not read, such as the runner's database and settings. Not the
    /// whole data folder: the job's clone and worktree are in it (see [`crate::worktree`]), so an adapter
    /// refuses that.
    pub deny_read: Vec<PathBuf>,
    /// Name and email for the agent's commits.
    pub commit_name: String,
    pub commit_email: String,
    pub timeouts: Timeouts,
    /// A dollar ceiling handed to the agent's own tool, when the adapter can honour one.
    pub max_usd: Option<f64>,
    /// The owner acknowledged that the job is not contained. Without this an uncontained adapter
    /// refuses to start.
    pub accept_not_contained: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timeouts {
    /// The longest the whole turn may take.
    pub wall: Duration,
    /// The longest the agent may print nothing.
    pub idle: Option<Duration>,
    /// How long a stopped agent has to end before it is killed.
    pub grace: Duration,
}

/// Token counts in the four classes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tokens {
    pub input: u64,
    pub output: u64,
    pub cache_creation: u64,
    pub cache_read: u64,
}

impl Tokens {
    /// The figure budgets and limits read, as `CostFigure.tokens`: cache reads are not counted.
    pub fn billable(&self) -> u64 {
        self.input
            .saturating_add(self.output)
            .saturating_add(self.cache_creation)
    }

    /// An estimate at a price table's prices: per class when the table has all four, else blended.
    pub fn estimate_usd(&self, t: &PriceTable) -> f64 {
        match (
            t.per_million_input,
            t.per_million_output,
            t.per_million_cache_creation,
            t.per_million_cache_read,
        ) {
            (Some(i), Some(o), Some(w), Some(r)) => {
                (self.input as f64 * i
                    + self.output as f64 * o
                    + self.cache_creation as f64 * w
                    + self.cache_read as f64 * r)
                    / 1e6
            }
            _ => project_core::prices::compute_cost(Some(self.billable()), None, t),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentEvent {
    Started {
        session_id: String,
        model: String,
    },
    /// One tool call: its name and, for file tools, the path.
    Step {
        tool: String,
        path: Option<String>,
    },
    /// The running total so far.
    Usage(Tokens),
    /// Model messages so far. The runner counts these against the job's turn limit.
    Turn(u64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Succeeded,
    /// The agent or its tool reported a failure, or exited without success.
    AgentError,
    /// The tool's own dollar or turn ceiling.
    LimitHit,
    TimedOut,
    /// Nothing printed for the idle limit.
    Stalled,
    Stopped,
    /// The output could not be read as the expected stream.
    Malformed,
    OutputTooLarge,
    /// The agent started with more access than was asked for, and was killed.
    Refused,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub outcome: Outcome,
    pub session_id: Option<String>,
    pub usage: Tokens,
    /// The agent tool's own estimate. `None` when the turn did not finish. Never a bill.
    pub estimated_usd: Option<f64>,
    pub duration: Duration,
    pub turns: u64,
    pub steps: u64,
    /// Output lines that were too long or not JSON, and so were not read.
    pub unread_lines: u64,
}

/// What an adapter can report and restrict. The runner refuses a job whose limits an adapter cannot
/// honour rather than recording them as enforced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capabilities {
    pub usage: bool,
    /// Usage arrives while the turn runs. Without it, a token or dollar limit is only checked when the
    /// turn ends.
    pub live_usage: bool,
    pub estimated_cost: bool,
    pub dollar_limit: bool,
    pub turn_limit: bool,
    pub tool_allowlist: bool,
    pub sandbox: bool,
}

/// What still stands between the agent and the owner's access.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Containment {
    /// Shell commands run in the tool's sandbox.
    pub sandbox: bool,
    pub gaps: Vec<&'static str>,
}

impl Containment {
    pub fn warning(&self) -> Option<String> {
        (!self.gaps.is_empty()).then(|| format!("not contained: {}", self.gaps.join("; ")))
    }
}

/// Stops a running turn from another thread.
#[derive(Debug, Clone, Default)]
pub struct StopFlag(Arc<AtomicBool>);

impl StopFlag {
    pub fn stop(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    pub fn is_stopped(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// The job could not be started. Nothing is left running.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Invalid(&'static str),
    NotContained(String),
    Spawn(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Invalid(why) => write!(f, "the job was refused: {why}"),
            Error::NotContained(w) => {
                write!(f, "the job needs the owner's acknowledgement: {w}")
            }
            Error::Spawn(why) => write!(f, "the agent could not be started: {why}"),
        }
    }
}

impl std::error::Error for Error {}

pub trait Adapter {
    fn name(&self) -> &'static str;
    fn capabilities(&self) -> Capabilities;
    fn containment(&self) -> Containment;
    /// Runs one turn to its end, handing each event to `sink`. Blocks; `stop` ends it early.
    fn run(
        &self,
        job: &JobSpec,
        stop: &StopFlag,
        sink: &mut dyn FnMut(&AgentEvent),
    ) -> Result<Report, Error>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimates_are_per_class_when_the_table_has_the_classes() {
        let u = Tokens {
            input: 1_000_000,
            output: 1_000_000,
            cache_creation: 1_000_000,
            cache_read: 1_000_000,
        };
        assert_eq!(u.billable(), 3_000_000);
        let blended = PriceTable {
            per_million_tokens: 2.0,
            ..Default::default()
        };
        assert_eq!(u.estimate_usd(&blended), 6.0);
        let classes = PriceTable {
            per_million_input: Some(1.0),
            per_million_output: Some(2.0),
            per_million_cache_creation: Some(3.0),
            per_million_cache_read: Some(4.0),
            ..blended
        };
        assert_eq!(u.estimate_usd(&classes), 10.0);
    }
}
