//! The runner's SQLite database: jobs, job events, runs, usage and the audit log, with the run lock.
//!
//! - Every change is one `IMMEDIATE` transaction, so the run lock holds across processes and a job's
//!   state, events and audit entry can never disagree.
//! - `audit`, `job_events` and `approvals` refuse update and delete (triggers). This stops mistakes,
//!   not a program that edits the file: the log is evidence, not tamper-proof.
//! - Only fixed codes, ids, hashes, a repository name, a tracker path and, for each agent turn, its
//!   step and the names of its tool and model are stored: no item text, no prompt, no agent output, no file contents, no credentials.
//! - A database that is corrupt, altered, foreign or newer than this build is refused.

use crate::adapter::Tokens;
use crate::limits::Spent;
use crate::settings::{self, Off};
use crate::state::{next, Event, Facts, FailReason, Illegal, PullRequest, State, TurnStep};
use project_core::usage::is_model_name;
use rusqlite::types::Type;
use rusqlite::{
    params, Connection, OpenFlags, OptionalExtension, Transaction, TransactionBehavior,
};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// At most this many repositories have a running job. The database enforces it with a trigger.
pub const MAX_RUNNING: i64 = 3;

/// "PXRN": marks the file as a runner database.
const APPLICATION_ID: i64 = 0x5058_524e;

/// Schema changes in order. `user_version` is the number applied. Never edit a released entry: add one.
const MIGRATIONS: &[&str] = &[
    r#"
CREATE TABLE jobs (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  repo TEXT NOT NULL,
  item_id TEXT NOT NULL,
  state TEXT NOT NULL CHECK (state IN ('queued','launching','building','PR open','checks running','in review','merged','done','parked','blocked','needs decision','failed')),
  attempts INTEGER NOT NULL DEFAULT 0,
  pr_number INTEGER,
  pr_closed INTEGER NOT NULL DEFAULT 0,
  merged INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);
CREATE TABLE approvals (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  job_id INTEGER NOT NULL REFERENCES jobs(id),
  tracker_file TEXT NOT NULL,
  item_sha256 TEXT NOT NULL,
  prompt_sha256 TEXT NOT NULL,
  approved_at INTEGER NOT NULL
);
CREATE TABLE job_events (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  job_id INTEGER NOT NULL REFERENCES jobs(id),
  at INTEGER NOT NULL,
  event TEXT NOT NULL,
  from_state TEXT,
  to_state TEXT NOT NULL,
  reason TEXT,
  pr_number INTEGER
);
CREATE TABLE runs (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  job_id INTEGER NOT NULL REFERENCES jobs(id),
  attempt INTEGER NOT NULL,
  holder TEXT NOT NULL,
  started_at INTEGER NOT NULL,
  heartbeat_at INTEGER NOT NULL,
  ended_at INTEGER,
  outcome TEXT,
  session_id TEXT,
  UNIQUE (job_id, attempt)
);
CREATE TABLE usage (
  run_id INTEGER PRIMARY KEY REFERENCES runs(id),
  input_tokens INTEGER NOT NULL DEFAULT 0,
  output_tokens INTEGER NOT NULL DEFAULT 0,
  cache_creation_tokens INTEGER NOT NULL DEFAULT 0,
  cache_read_tokens INTEGER NOT NULL DEFAULT 0,
  estimated_usd_micros INTEGER,
  turns INTEGER NOT NULL DEFAULT 0,
  updated_at INTEGER NOT NULL
);
CREATE TABLE audit (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  at INTEGER NOT NULL,
  action TEXT NOT NULL,
  job_id INTEGER NOT NULL,
  repo TEXT NOT NULL,
  from_state TEXT,
  to_state TEXT NOT NULL,
  reason TEXT
);
CREATE TABLE run_locks (
  repo TEXT PRIMARY KEY,
  job_id INTEGER NOT NULL UNIQUE REFERENCES jobs(id),
  acquired_at INTEGER NOT NULL
);
CREATE TRIGGER run_locks_limit BEFORE INSERT ON run_locks
  WHEN (SELECT COUNT(*) FROM run_locks) >= 3 BEGIN SELECT RAISE(ABORT, 'run lock limit'); END;
CREATE TRIGGER audit_no_update BEFORE UPDATE ON audit BEGIN SELECT RAISE(ABORT, 'audit is append-only'); END;
CREATE TRIGGER audit_no_delete BEFORE DELETE ON audit BEGIN SELECT RAISE(ABORT, 'audit is append-only'); END;
CREATE TRIGGER audit_no_replace BEFORE INSERT ON audit
  WHEN EXISTS (SELECT 1 FROM audit WHERE id = NEW.id) BEGIN SELECT RAISE(ABORT, 'audit is append-only'); END;
CREATE TRIGGER job_events_no_update BEFORE UPDATE ON job_events BEGIN SELECT RAISE(ABORT, 'job events are append-only'); END;
CREATE TRIGGER job_events_no_delete BEFORE DELETE ON job_events BEGIN SELECT RAISE(ABORT, 'job events are append-only'); END;
CREATE TRIGGER job_events_no_replace BEFORE INSERT ON job_events
  WHEN EXISTS (SELECT 1 FROM job_events WHERE id = NEW.id) BEGIN SELECT RAISE(ABORT, 'job events are append-only'); END;
CREATE TRIGGER approvals_no_update BEFORE UPDATE ON approvals BEGIN SELECT RAISE(ABORT, 'approvals do not change'); END;
CREATE TRIGGER approvals_no_delete BEFORE DELETE ON approvals BEGIN SELECT RAISE(ABORT, 'approvals do not change'); END;
CREATE TRIGGER approvals_no_replace BEFORE INSERT ON approvals
  WHEN EXISTS (SELECT 1 FROM approvals WHERE id = NEW.id) BEGIN SELECT RAISE(ABORT, 'approvals do not change'); END;
"#,
    r#"
ALTER TABLE usage ADD COLUMN duration_ms INTEGER NOT NULL DEFAULT 0;
ALTER TABLE usage ADD COLUMN unpriced_turns INTEGER NOT NULL DEFAULT 0;
"#,
    r#"
CREATE TABLE marks (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  job_id INTEGER NOT NULL REFERENCES jobs(id),
  kind TEXT NOT NULL CHECK (kind IN ('pushed','branch','checks','line','review')),
  value TEXT NOT NULL,
  at INTEGER NOT NULL
);
CREATE TABLE pauses (
  repo TEXT PRIMARY KEY,
  reason TEXT NOT NULL,
  at INTEGER NOT NULL
);
"#,
    // Two more kinds of mark, for auto-merge: a CHECK can only be changed by making the table again.
    r#"
CREATE TABLE marks_new (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  job_id INTEGER NOT NULL REFERENCES jobs(id),
  kind TEXT NOT NULL CHECK (kind IN ('pushed','branch','checks','line','review','automerge','automergeoff')),
  value TEXT NOT NULL,
  at INTEGER NOT NULL
);
INSERT INTO marks_new SELECT id, job_id, kind, value, at FROM marks;
DROP TABLE marks;
ALTER TABLE marks_new RENAME TO marks;
"#,
    // Of the last turn of the run. NULL in runs from before, and while its agent has not named a model.
    r#"
ALTER TABLE runs ADD COLUMN tool TEXT;
ALTER TABLE runs ADD COLUMN model TEXT;
"#,
    // One line per agent turn, in place of the two columns above. `step` is NULL where only those were kept.
    r#"
CREATE TABLE turns (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  run_id INTEGER NOT NULL REFERENCES runs(id),
  started_at INTEGER NOT NULL,
  step TEXT,
  tool TEXT NOT NULL,
  model TEXT
);
CREATE INDEX turns_by_run ON turns (run_id);
INSERT INTO turns (run_id, started_at, tool, model)
  SELECT id, started_at, tool, model FROM runs WHERE tool IS NOT NULL ORDER BY id;
ALTER TABLE runs DROP COLUMN tool;
ALTER TABLE runs DROP COLUMN model;
"#,
    // Which item it is, whatever became of its row. NULL in rows from before, whose `item_sha256` is of the item's short text.
    r#"
ALTER TABLE approvals ADD COLUMN name_sha256 TEXT;
"#,
];

pub fn database_file(data_dir: &Path) -> PathBuf {
    data_dir.join("runner.db")
}

#[derive(Debug)]
pub enum Error {
    /// The runner is off.
    Off(Off),
    /// The repository is not in the settings file's list.
    NotEnabled,
    Illegal(Illegal),
    /// Another job holds this repository's run lock, or is merged and not yet done.
    RepositoryBusy,
    /// [`MAX_RUNNING`] jobs are already running.
    TooManyRunning,
    NoSuchJob,
    /// The same item already has an unfinished job. [`Store::reapprove`] replaces its approval.
    Duplicate,
    /// Only an unmerged job that is queued or stopped can be approved again.
    CannotReapprove,
    /// The tracker row or the dev-lead prompt is not what the owner last approved.
    ApprovalChanged,
    /// The owner's global stop is on (see [`crate::stop`]).
    Stopped,
    /// The owner paused the repository.
    Paused,
    /// An agent turn goes through [`Store::launch`] or [`Store::request_fix`], which check the approval.
    ApprovalNotChecked,
    /// This process does not own the job's open run, or another runner has replaced it.
    NotHolder,
    Invalid(&'static str),
    /// The database cannot be trusted.
    Refused(&'static str),
    Database(rusqlite::Error),
    Io(std::io::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Off(why) => write!(f, "the runner is off: {why}"),
            Error::NotEnabled => f.write_str("the repository is not enabled for the runner"),
            Error::Illegal(e) => e.fmt(f),
            Error::RepositoryBusy => f.write_str("another job in this repository is not finished"),
            Error::TooManyRunning => write!(f, "{MAX_RUNNING} jobs are already running"),
            Error::NoSuchJob => f.write_str("there is no such job"),
            Error::Duplicate => f.write_str("this item already has an unfinished job"),
            Error::CannotReapprove => {
                f.write_str("only an unmerged job that is queued or stopped can be approved again")
            }
            Error::ApprovalChanged => {
                f.write_str("the item or the prompt changed since the owner approved it")
            }
            Error::Stopped => f.write_str("the owner's global stop is on"),
            Error::Paused => f.write_str("the owner paused the repository"),
            Error::ApprovalNotChecked => f.write_str("starting an agent must check the approval"),
            Error::NotHolder => f.write_str("this process does not hold the job's run"),
            Error::Invalid(what) => write!(f, "not a valid {what}"),
            Error::Refused(why) => write!(f, "the runner database is refused: {why}"),
            Error::Database(e) => write!(f, "database error: {e}"),
            Error::Io(e) => write!(f, "file error: {e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        use rusqlite::Error as E;
        match e {
            // Only a database edited by hand holds such a value.
            E::FromSqlConversionFailure(..)
            | E::InvalidColumnType(..)
            | E::IntegralValueOutOfRange(..) => {
                Error::Refused("it holds a value this build does not know")
            }
            e => Error::Database(e),
        }
    }
}
impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}
impl From<Illegal> for Error {
    fn from(e: Illegal) -> Self {
        Error::Illegal(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// One line of the audit log, job changes and the owner's actions alike.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogLine {
    pub id: i64,
    pub at: i64,
    pub action: String,
    pub job_id: Option<i64>,
    pub repository: Option<String>,
    pub to: Option<String>,
    pub reason: Option<String>,
}

/// One item the owner approved. The text and prompt are hashed, never stored.
pub struct Approval<'a> {
    pub repository: &'a str,
    pub item_id: &'a str,
    /// The tracker file, relative to the repository root.
    pub tracker_file: &'a str,
    /// What the scan calls the item, without its check. It tells which item this is after its row changed.
    pub name: &'a str,
    /// The scan's short text of the item, which is all that an approval of an earlier version was of.
    pub short_text: &'a str,
    /// All that the owner was shown of the item: its whole row, and its check.
    pub item_text: &'a str,
    /// The same of every other row of the tracker file.
    pub others: &'a [String],
    /// The dev-lead prompt as it was when the owner approved.
    pub prompt: &'a [u8],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    pub id: i64,
    pub repository: String,
    pub item_id: String,
    pub state: State,
    pub attempts: u32,
    pub pr: Option<PullRequest>,
    pub merged: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobEvent {
    pub at: i64,
    pub event: String,
    pub from: Option<State>,
    pub to: State,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditEntry {
    pub id: i64,
    pub at: i64,
    pub action: String,
    pub job_id: i64,
    pub repository: String,
    pub to: State,
    pub reason: Option<String>,
}

/// What a job's agent turns used, summed over its attempts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobUsage {
    pub job_id: i64,
    /// Input, output and cache creation, as budgets count them. `None` when no turn reported.
    pub tokens: Option<u64>,
    pub cache_read: Option<u64>,
    /// Time spent launching or building, not waiting for checks or a review. A turn still under way is
    /// not counted, and a recovered one only up to its last heartbeat.
    pub seconds: Option<u64>,
}

/// One agent turn of a job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Turn {
    pub attempt: u32,
    /// For a turn without a step, when its attempt started.
    pub started_at: i64,
    /// `None` for a turn from before the step was kept.
    pub step: Option<TurnStep>,
    /// The adapter it was started with.
    pub tool: String,
    /// `None` until the agent names a model, and when it never did.
    pub model: Option<String>,
}

/// What the records say of a job besides the job itself.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JobFacts {
    /// The state a stopped job was in before it stopped. `None` for a job that is not stopped.
    pub stopped_at: Option<State>,
    /// Turns on its open pull request, beside its attempts.
    pub further_turns: u32,
    /// The adapter of the last turn, and the model its agent named so far.
    pub tool: Option<String>,
    pub model: Option<String>,
}

/// The open run of a job that may have been left behind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaleRun {
    pub job_id: i64,
    pub attempt: u32,
    /// Process id of the runner that held it.
    pub pid: u32,
    pub heartbeat_at: i64,
    holder: String,
}

/// What the merge loop has to remember about a job across restarts: commit ids, hashed branch names and comment
/// numbers only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// A commit the runner pushed to the job's branch.
    Pushed,
    /// The hash of a branch the runner pushed for the job.
    Branch,
    /// A head whose failing checks already started a turn.
    Checks,
    /// The newest line comment and review that already started a turn.
    Line,
    Review,
    /// A pull request and head auto-merge was asked for, and one where the runner's request no longer
    /// stands.
    AutoMerge,
    AutoMergeOff,
}

impl Mark {
    fn code(self) -> &'static str {
        match self {
            Mark::Pushed => "pushed",
            Mark::Branch => "branch",
            Mark::Checks => "checks",
            Mark::Line => "line",
            Mark::Review => "review",
            Mark::AutoMerge => "automerge",
            Mark::AutoMergeOff => "automergeoff",
        }
    }
}

struct Checked {
    repo: String,
    file: String,
    name: String,
    short_text: String,
    item: String,
    others: HashSet<String>,
    prompt: String,
}

/// Whether the item has a job that is not done: one with the same approval, or one that does not wait for the
/// owner and was approved as this item before its row changed. An earlier version took a goal, a value or an effort in the short text for a
/// part of the name. A job whose row still stands beside this one is
/// that row's.
fn has_unfinished_job(conn: &Connection, a: &Checked, except: Option<i64>) -> Result<bool> {
    let mut jobs = conn.prepare(
        "SELECT p.item_sha256 FROM jobs j JOIN approvals p ON p.id = (SELECT MAX(id) FROM approvals WHERE job_id = j.id)
         WHERE j.repo = ?1 AND j.state <> 'done' AND j.id IS NOT ?3 AND (p.item_sha256 = ?2
           OR (p.name_sha256 IN (?4, ?5) OR p.name_sha256 IS NULL AND p.item_sha256 = ?5) AND j.state NOT IN ('parked','blocked','needs decision'))",
    )?;
    let of = params![a.repo, a.item, except, a.name, a.short_text];
    let approved = jobs.query_map(of, |r| r.get::<_, String>(0))?;
    for item in approved {
        let item = item?;
        if item == a.item || !a.others.contains(&item) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn insert_approval(tx: &Transaction, job_id: i64, a: &Checked, now: i64) -> Result<()> {
    tx.execute(
        "INSERT INTO approvals (job_id, tracker_file, item_sha256, prompt_sha256, approved_at, name_sha256) VALUES (?1,?2,?3,?4,?5,?6)",
        params![job_id, a.file, a.item, a.prompt, now, a.name],
    )?;
    Ok(())
}

fn matches_approval(
    conn: &Connection,
    job_id: i64,
    tracker_file: &str,
    item_text: &str,
    prompt: &[u8],
) -> Result<bool> {
    let (item, approved_prompt): (String, String) = conn
        .query_row(
            "SELECT item_sha256, prompt_sha256 FROM approvals WHERE job_id = ?1 ORDER BY id DESC LIMIT 1",
            [job_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .ok_or(Error::NoSuchJob)?;
    Ok(
        relative(tracker_file).is_some_and(|file| item == item_sha256(&file, item_text))
            && approved_prompt == sha256(&[prompt]),
    )
}

/// Whether the store behind `holder` was opened after the one behind `mine`. A holder this build did
/// not write counts as later, so nothing is taken from it.
fn opened_later(holder: &str, mine: &str) -> bool {
    let opened = |h: &str| h.split_once(':').and_then(|(_, t)| t.parse::<u128>().ok());
    opened(holder).is_none_or(|t| Some(t) > opened(mine))
}

/// The holder, attempt and heartbeat of the job's open run while an agent turn is under way.
fn open_turn(conn: &Connection, job_id: i64) -> Result<Option<(String, u32, i64)>> {
    Ok(conn
        .query_row(
            "SELECT r.holder, r.attempt, r.heartbeat_at FROM runs r JOIN jobs j ON j.id = r.job_id
             WHERE r.job_id = ?1 AND r.ended_at IS NULL AND j.state IN ('launching','building')",
            [job_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?)
}

pub struct Store {
    conn: Connection,
    data_dir: PathBuf,
    /// Identifies this process's runs: process id and the time the store was opened.
    holder: String,
    /// Jobs this store started an agent turn for, so it can tell when another runner replaced it.
    held: HashSet<i64>,
}

pub(crate) fn sha256(parts: &[&[u8]]) -> String {
    let mut h = Sha256::new();
    for p in parts {
        // Length first, so two different splits of the same bytes differ.
        h.update((p.len() as u64).to_le_bytes());
        h.update(p);
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// Characters that reorder or hide the text around them on screen.
pub fn is_unsafe_to_show(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn plain(s: &str, max: usize) -> bool {
    !s.trim().is_empty() && s.len() <= max && !s.chars().any(is_unsafe_to_show)
}

/// The one spelling of a path inside the repository, with `/` between the parts, so another spelling
/// of the same file cannot pass the duplicate check. `None` for anything else.
pub(crate) fn relative(s: &str) -> Option<String> {
    let s = s.replace('\\', "/");
    let ok = plain(&s, 300)
        && s.split('/').all(|p| !matches!(p, "" | "." | ".."))
        && Path::new(&s)
            .components()
            .all(|c| matches!(c, Component::Normal(_)));
    ok.then_some(s)
}

/// What the hash of an approved item is of. An approval stored under another scheme matches nothing, so its
/// job waits for the owner: before this one, a hash could be of a part of the row.
const ITEM_SCHEME: &[u8] = b"whole row and check";

/// The hash of a tracker row with its check. Surrounding white space is not part of the item.
fn item_sha256(tracker_file: &str, item_text: &str) -> String {
    sha256(&[
        ITEM_SCHEME,
        tracker_file.as_bytes(),
        item_text.trim().as_bytes(),
    ])
}

fn check_regular(path: &Path) -> Result<()> {
    if fs::symlink_metadata(path)?.file_type().is_file() {
        Ok(())
    } else {
        Err(Error::Refused("it is not a regular file"))
    }
}

/// Builds a new database beside its final name and then links it there, so the database is never seen
/// empty or half made: an empty file at that name was emptied by something else. The file is owner-only
/// before SQLite sees it, and SQLite gives its journal the same permissions. On Windows it inherits the
/// user-only access of the app data folder.
fn create(path: &Path) -> Result<()> {
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    let new = path.with_extension(format!(
        "new-{}-{nanos}-{}",
        std::process::id(),
        SEQUENCE.fetch_add(1, Ordering::Relaxed)
    ));
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    opts.open(&new)?;
    let made = (|| {
        let mut conn = connect(&new)?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        apply_migrations(&tx, 0)?;
        tx.commit()?;
        drop(conn);
        // Unlike a rename, a link never replaces a database another process made first.
        match fs::hard_link(&new, path) {
            Err(e) if e.kind() != ErrorKind::AlreadyExists => Err(e.into()),
            _ => Ok(()),
        }
    })();
    let _ = fs::remove_file(&new);
    made
}

/// How long to wait for a lock another process holds.
const BUSY_WAIT: Duration = Duration::from_secs(10);

fn connect(path: &Path) -> Result<Connection> {
    connect_within(path, BUSY_WAIT)
}

fn connect_within(path: &Path, wait: Duration) -> Result<Connection> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    conn.busy_timeout(wait)?;
    conn.execute_batch("PRAGMA foreign_keys=ON; PRAGMA recursive_triggers=ON; PRAGMA trusted_schema=OFF; PRAGMA synchronous=FULL;")?;
    let check: String = conn.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
    if check != "ok" {
        return Err(Error::Refused("it is corrupt"));
    }
    Ok(conn)
}

fn schema(conn: &Connection) -> Result<Vec<(String, String)>> {
    let mut q = conn
        .prepare("SELECT name, sql FROM sqlite_schema WHERE sql IS NOT NULL ORDER BY type, name")?;
    let rows = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn version(conn: &Connection) -> Result<usize> {
    let v: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    let app: i64 = conn.query_row("PRAGMA application_id", [], |r| r.get(0))?;
    if app != APPLICATION_ID || v <= 0 {
        return Err(Error::Refused("it is not a runner database"));
    }
    if v as usize > MIGRATIONS.len() {
        return Err(Error::Refused("it was written by a newer version"));
    }
    Ok(v as usize)
}

/// The tables and triggers must be exactly what the migrations make: one changed, missing or added can
/// take the guarantees away.
fn check_schema(conn: &Connection) -> Result<()> {
    let fresh = Connection::open_in_memory()?;
    for m in MIGRATIONS {
        fresh.execute_batch(m)?;
    }
    if schema(&fresh)? == schema(conn)? {
        Ok(())
    } else {
        Err(Error::Refused("its tables or triggers were changed"))
    }
}

fn apply_migrations(tx: &Transaction, from: usize) -> Result<()> {
    for m in &MIGRATIONS[from..] {
        tx.execute_batch(m)?;
    }
    tx.execute_batch(&format!(
        "PRAGMA application_id={APPLICATION_ID}; PRAGMA user_version={};",
        MIGRATIONS.len()
    ))?;
    Ok(())
}

fn migrate(conn: &mut Connection) -> Result<()> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let from = version(&tx)?;
    if from < MIGRATIONS.len() {
        apply_migrations(&tx, from)?;
    }
    check_schema(&tx)?;
    tx.commit()?;
    Ok(())
}

fn state_col(s: String) -> rusqlite::Result<State> {
    State::parse(&s).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(0, Type::Text, "unknown state".into())
    })
}

const JOB_COLUMNS: &str =
    "id, repo, item_id, state, attempts, pr_number, pr_closed, merged, created_at, updated_at";

fn job_row(r: &rusqlite::Row) -> rusqlite::Result<Job> {
    let pr: Option<u32> = r.get(5)?;
    let closed: bool = r.get(6)?;
    Ok(Job {
        id: r.get(0)?,
        repository: r.get(1)?,
        item_id: r.get(2)?,
        state: state_col(r.get(3)?)?,
        attempts: r.get(4)?,
        pr: pr.map(|number| PullRequest { number, closed }),
        merged: r.get(7)?,
        created_at: r.get(8)?,
        updated_at: r.get(9)?,
    })
}

fn load_job(conn: &Connection, id: i64) -> Result<Job> {
    conn.query_row(
        &format!("SELECT {JOB_COLUMNS} FROM jobs WHERE id = ?1"),
        [id],
        job_row,
    )
    .optional()?
    .ok_or(Error::NoSuchJob)
}

#[allow(clippy::too_many_arguments)]
fn record(
    tx: &Transaction,
    job: &Job,
    event: &str,
    from: Option<State>,
    to: State,
    reason: Option<&str>,
    pr: Option<u32>,
    now: i64,
) -> Result<()> {
    let from = from.map(State::code);
    tx.execute(
        "INSERT INTO job_events (job_id, at, event, from_state, to_state, reason, pr_number) VALUES (?1,?2,?3,?4,?5,?6,?7)",
        params![job.id, now, event, from, to.code(), reason, pr],
    )?;
    tx.execute(
        "INSERT INTO audit (at, action, job_id, repo, from_state, to_state, reason) VALUES (?1,?2,?3,?4,?5,?6,?7)",
        params![now, event, job.id, job.repository, from, to.code(), reason],
    )?;
    Ok(())
}

/// One transition inside the caller's transaction: the lock, the run, the job, its event and the audit entry.
fn transition(tx: &Transaction, holder: &str, id: i64, event: Event, now: i64) -> Result<Job> {
    let job = load_job(tx, id)?;
    let facts = Facts {
        state: job.state,
        attempts: job.attempts,
        pr: job.pr,
        merged: job.merged,
    };
    let to = next(&facts, event)?;
    let mut attempts = job.attempts;
    match event {
        Event::Launch => {
            let busy: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM run_locks WHERE repo = ?1) OR EXISTS (SELECT 1 FROM jobs WHERE repo = ?1 AND merged = 1 AND state <> 'done')",
                [&job.repository],
                |r| r.get(0),
            )?;
            if busy {
                return Err(Error::RepositoryBusy);
            }
            let running: i64 = tx.query_row("SELECT COUNT(*) FROM run_locks", [], |r| r.get(0))?;
            if running >= MAX_RUNNING {
                return Err(Error::TooManyRunning);
            }
            attempts += 1;
            tx.execute(
                "INSERT INTO run_locks (repo, job_id, acquired_at) VALUES (?1,?2,?3)",
                params![job.repository, id, now],
            )?;
            tx.execute(
                "INSERT INTO runs (job_id, attempt, holder, started_at, heartbeat_at) VALUES (?1,?2,?3,?4,?4)",
                params![id, attempts, holder, now],
            )?;
        }
        // A further turn of the same attempt, possibly by a restarted runner.
        Event::FixRequested => {
            let n = tx.execute(
                "UPDATE runs SET holder = ?2, heartbeat_at = ?3 WHERE job_id = ?1 AND ended_at IS NULL
                 AND EXISTS (SELECT 1 FROM run_locks WHERE job_id = ?1)",
                params![id, holder, now],
            )?;
            if n != 1 {
                return Err(Error::Refused("a running job has no run lock"));
            }
        }
        _ => {}
    }
    let mut pr = job.pr;
    let mut merged = job.merged;
    match event {
        Event::PrOpened { number } | Event::PrFound { number } => {
            pr = Some(PullRequest {
                number,
                closed: false,
            })
        }
        Event::ClosedUnmerged => pr = pr.map(|p| PullRequest { closed: true, ..p }),
        Event::Merged => {
            pr = pr.map(|p| PullRequest { closed: false, ..p });
            merged = true;
        }
        _ => {}
    }
    tx.execute(
        "UPDATE jobs SET state = ?2, attempts = ?3, pr_number = ?4, pr_closed = ?5, merged = ?6, updated_at = ?7 WHERE id = ?1",
        params![id, to.code(), attempts, pr.map(|p| p.number), pr.is_some_and(|p| p.closed), merged, now],
    )?;
    if !to.is_running() {
        tx.execute("DELETE FROM run_locks WHERE job_id = ?1", [id])?;
        tx.execute(
            "UPDATE runs SET ended_at = ?2, outcome = ?3 WHERE job_id = ?1 AND ended_at IS NULL",
            params![id, now, to.code()],
        )?;
    }
    record(
        tx,
        &job,
        event.code(),
        Some(job.state),
        to,
        event.reason(),
        pr.map(|p| p.number),
        now,
    )?;
    load_job(tx, id)
}

impl Store {
    /// Opens or creates the database, only if the settings file turns the runner on.
    pub fn open(data_dir: &Path) -> Result<Store> {
        Self::open_within(data_dir, BUSY_WAIT)
    }

    /// As [`Store::open`], waiting at most `wait` for each lock another process holds.
    pub(crate) fn open_within(data_dir: &Path, wait: Duration) -> Result<Store> {
        settings::load(data_dir).map_err(Error::Off)?;
        let path = database_file(data_dir);
        match check_regular(&path) {
            Err(Error::Io(e)) if e.kind() == ErrorKind::NotFound => create(&path)?,
            other => other?,
        }
        #[cfg(unix)]
        fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
        let mut conn = connect_within(&path, wait)?;
        migrate(&mut conn)?;
        Ok(Store::new(conn, data_dir))
    }

    /// For looking only: never creates, migrates or writes. `None` when there is no database yet.
    pub fn open_read_only(data_dir: &Path) -> Result<Option<Store>> {
        Self::open_read_only_within(data_dir, BUSY_WAIT)
    }

    /// As [`Store::open_read_only`], waiting at most `wait` for each lock another process holds.
    pub(crate) fn open_read_only_within(data_dir: &Path, wait: Duration) -> Result<Option<Store>> {
        settings::load(data_dir).map_err(Error::Off)?;
        let path = database_file(data_dir);
        match check_regular(&path) {
            Err(Error::Io(e)) if e.kind() == ErrorKind::NotFound => return Ok(None),
            other => other?,
        }
        // Opened for writing so SQLite can roll back what a crash left, then limited to queries.
        let conn = connect_within(&path, wait)?;
        conn.execute_batch("PRAGMA query_only=ON;")?;
        if version(&conn)? != MIGRATIONS.len() {
            return Err(Error::Refused("it needs a migration"));
        }
        check_schema(&conn)?;
        Ok(Some(Store::new(conn, data_dir)))
    }

    fn new(conn: Connection, data_dir: &Path) -> Store {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default();
        Store {
            conn,
            data_dir: data_dir.to_path_buf(),
            holder: format!("{}:{nanos}", std::process::id()),
            held: HashSet::new(),
        }
    }

    /// The settings are read again each time, so turning the runner off takes effect at once.
    fn require_enabled(&self, repository: &str) -> Result<()> {
        if settings::load(&self.data_dir)
            .map_err(Error::Off)?
            .allows(repository)
        {
            Ok(())
        } else {
            Err(Error::NotEnabled)
        }
    }

    /// Records the owner's approval and queues the job.
    pub fn approve(&mut self, a: &Approval, now: i64) -> Result<i64> {
        let checked = self.check(a)?;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if has_unfinished_job(&tx, &checked, None)? {
            return Err(Error::Duplicate);
        }
        tx.execute(
            "INSERT INTO jobs (repo, item_id, state, created_at, updated_at) VALUES (?1,?2,'queued',?3,?3)",
            params![checked.repo, a.item_id, now],
        )?;
        let id = tx.last_insert_rowid();
        insert_approval(&tx, id, &checked, now)?;
        let job = load_job(&tx, id)?;
        record(&tx, &job, "approve", None, State::Queued, None, None, now)?;
        tx.commit()?;
        self.export();
        Ok(id)
    }

    /// Replaces the approval of a job that is not running, after the item or the dev-lead prompt
    /// changed. The caller names the job: item ids shift between scans, so they cannot. The job keeps
    /// its state, and earlier approvals stay on record.
    pub fn reapprove(&mut self, job_id: i64, a: &Approval, now: i64) -> Result<()> {
        let checked = self.check(a)?;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let job = load_job(&tx, job_id)?;
        let waiting = matches!(
            job.state,
            State::Queued | State::Parked | State::Blocked | State::NeedsDecision | State::Failed
        );
        if !waiting || job.merged || job.repository != checked.repo {
            return Err(Error::CannotReapprove);
        }
        if has_unfinished_job(&tx, &checked, Some(job_id))? {
            return Err(Error::Duplicate);
        }
        insert_approval(&tx, job_id, &checked, now)?;
        tx.execute(
            "UPDATE jobs SET item_id = ?2, updated_at = ?3 WHERE id = ?1",
            params![job_id, a.item_id, now],
        )?;
        record(
            &tx,
            &job,
            "reapprove",
            Some(job.state),
            job.state,
            None,
            None,
            now,
        )?;
        tx.commit()?;
        self.export();
        Ok(())
    }

    /// Validates an approval and hashes what it approves.
    fn check(&self, a: &Approval) -> Result<Checked> {
        let repo = settings::repository(a.repository).ok_or(Error::Invalid("repository"))?;
        if !plain(a.item_id, 64) {
            return Err(Error::Invalid("item id"));
        }
        let file = relative(a.tracker_file).ok_or(Error::Invalid("tracker file path"))?;
        if a.item_text.trim().is_empty() {
            return Err(Error::Invalid("item text"));
        }
        self.require_enabled(&repo)?;
        let hash = |text: &str| sha256(&[file.as_bytes(), text.trim().as_bytes()]);
        Ok(Checked {
            name: hash(a.name),
            short_text: hash(a.short_text),
            item: item_sha256(&file, a.item_text),
            others: a.others.iter().map(|o| item_sha256(&file, o)).collect(),
            prompt: sha256(&[a.prompt]),
            repo,
            file,
        })
    }

    /// Whether the tracker row and the dev-lead prompt are still the ones the owner last approved.
    pub fn approval_matches(
        &self,
        job_id: i64,
        tracker_file: &str,
        item_text: &str,
        prompt: &[u8],
    ) -> Result<bool> {
        matches_approval(&self.conn, job_id, tracker_file, item_text, prompt)
    }

    /// Takes the repository's run lock and starts an attempt, only if the tracker row and the prompt
    /// are the ones the owner last approved.
    pub fn launch(
        &mut self,
        job_id: i64,
        tracker_file: &str,
        item_text: &str,
        prompt: &[u8],
        now: i64,
    ) -> Result<Job> {
        let approved = Some((tracker_file, item_text, prompt));
        self.change(job_id, Event::Launch, approved, now)
    }

    /// Starts a further agent turn for a failing check or a review comment, on the same terms as
    /// [`Store::launch`]: the tracker row and the prompt must still be the approved ones.
    pub fn request_fix(
        &mut self,
        job_id: i64,
        tracker_file: &str,
        item_text: &str,
        prompt: &[u8],
        now: i64,
    ) -> Result<Job> {
        let approved = Some((tracker_file, item_text, prompt));
        self.change(job_id, Event::FixRequested, approved, now)
    }

    /// Applies one event that starts no agent. An illegal transition is an error and changes nothing.
    ///
    /// A runner that was replaced cannot change the newer attempt. What an agent turn reports is
    /// accepted only from the process that holds the job's open run. So is a failure or a request for
    /// a decision while a turn is running. Neither is accepted from a runner that another has replaced:
    /// one that had started a turn for the job, or was opened before the latest holder's store (by the
    /// wall clock). Both events free the run lock, and a fix turn is refused on the same terms, since it
    /// takes the run over. What the owner does and what GitHub shows about a
    /// recorded pull request are accepted from any process.
    pub fn apply(&mut self, job_id: i64, event: Event, now: i64) -> Result<Job> {
        if event.starts_an_agent() {
            return Err(Error::ApprovalNotChecked);
        }
        self.change(job_id, event, None, now)
    }

    /// Records a pull request that a runner opened and stopped before writing down. The caller has
    /// matched it to the job on GitHub. If another process still holds an agent turn for the job,
    /// `is_gone` must confirm that nothing of it is running, as for [`Store::recover_stale`].
    pub fn recover_pr(
        &mut self,
        job_id: i64,
        number: u32,
        now: i64,
        is_gone: impl FnOnce(&StaleRun) -> bool,
    ) -> Result<Job> {
        let abandoned = match open_turn(&self.conn, job_id)? {
            Some((holder, attempt, heartbeat_at)) if holder != self.holder => {
                // A holder this build did not write names no process to check.
                let pid = holder.split(':').next().and_then(|p| p.parse().ok());
                let run = StaleRun {
                    job_id,
                    attempt,
                    pid: pid.ok_or(Error::NotHolder)?,
                    heartbeat_at,
                    holder,
                };
                if !is_gone(&run) {
                    return Err(Error::NotHolder);
                }
                Some(run)
            }
            _ => None,
        };
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Nothing may have changed while `is_gone` looked.
        if let Some((holder, _, heartbeat_at)) = open_turn(&tx, job_id)? {
            let seen = abandoned
                .as_ref()
                .is_some_and(|r| r.holder == holder && r.heartbeat_at == heartbeat_at);
            if holder != self.holder && !seen {
                return Err(Error::NotHolder);
            }
        }
        let job = transition(&tx, &self.holder, job_id, Event::PrFound { number }, now)?;
        tx.commit()?;
        self.export();
        Ok(job)
    }

    /// One event in one transaction, after the checks for who sent it. `approved` is the tracker file,
    /// row and prompt as they are now, for an event that starts an agent.
    fn change(
        &mut self,
        job_id: i64,
        event: Event,
        approved: Option<(&str, &str, &[u8])>,
        now: i64,
    ) -> Result<Job> {
        if event.starts_an_agent() {
            let repo = load_job(&self.conn, job_id)?.repository;
            self.require_enabled(&repo)?;
        }
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Looked at inside the transaction, as late as it can be.
        if event.starts_an_agent() {
            if crate::stop::is_stopped(&self.data_dir) {
                return Err(Error::Stopped);
            }
            if crate::stop::is_paused(&self.data_dir, &load_job(&tx, job_id)?.repository) {
                return Err(Error::Paused);
            }
        }
        if let Some((file, item, prompt)) = approved {
            if !matches_approval(&tx, job_id, file, item, prompt)? {
                return Err(Error::ApprovalChanged);
            }
        }
        // A failed check is read from GitHub, not reported by an agent.
        let from_agent = matches!(
            event,
            Event::AgentStarted
                | Event::PrOpened { .. }
                | Event::PrFound { .. }
                | Event::Fail(
                    FailReason::SetupError | FailReason::AgentError | FailReason::RunnerStopped
                )
        );
        // These are the runner's own judgement about an attempt.
        let judgement = matches!(
            event,
            Event::Fail(_) | Event::NeedsDecision(_) | Event::FixRequested
        );
        if from_agent || judgement {
            let other: Option<(bool, bool, String)> = tx
                .query_row(
                    "SELECT r.ended_at IS NULL, j.state IN ('launching','building'), r.holder FROM runs r JOIN jobs j ON j.id = r.job_id
                     WHERE r.job_id = ?1 AND r.holder <> ?2 AND r.attempt = (SELECT MAX(attempt) FROM runs WHERE job_id = ?1)",
                    params![job_id, self.holder],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?;
            if let Some((open, in_turn, holder)) = other {
                // Taken over: this store worked the job before, or the other one is newer.
                let replaced = self.held.contains(&job_id) || opened_later(&holder, &self.holder);
                if (from_agent && open) || (judgement && ((open && in_turn) || replaced)) {
                    return Err(Error::NotHolder);
                }
            }
        }
        let job = transition(&tx, &self.holder, job_id, event, now)?;
        tx.commit()?;
        if event.starts_an_agent() {
            self.held.insert(job_id);
        }
        self.export();
        Ok(job)
    }

    /// Shows that this process is still looking after the job's agent.
    pub fn heartbeat(&mut self, job_id: i64, now: i64) -> Result<()> {
        let n = self.conn.execute(
            "UPDATE runs SET heartbeat_at = ?3 WHERE job_id = ?1 AND holder = ?2 AND ended_at IS NULL",
            params![job_id, self.holder, now],
        )?;
        (n == 1).then_some(()).ok_or(Error::NotHolder)
    }

    /// Fails attempts that were left behind: the job is launching or building, its heartbeat is older than
    /// `stale_before`, and `is_gone` confirms that nothing of the attempt is still running. Age alone never
    /// frees a lock, so a sleeping laptop cannot start a second agent beside the first. Jobs that only wait
    /// on GitHub have no process and keep their lock.
    pub fn recover_stale(
        &mut self,
        stale_before: i64,
        now: i64,
        mut is_gone: impl FnMut(&StaleRun) -> bool,
    ) -> Result<Vec<i64>> {
        let candidates: Vec<StaleRun> = {
            let mut q = self.conn.prepare(
                "SELECT r.job_id, r.attempt, r.holder, r.heartbeat_at FROM runs r JOIN jobs j ON j.id = r.job_id
                 WHERE r.ended_at IS NULL AND j.state IN ('launching','building') AND r.heartbeat_at < ?1 ORDER BY r.job_id",
            )?;
            let rows = q.query_map([stale_before], |r| {
                let holder: String = r.get(2)?;
                // A holder this build did not write names no process to check, so its lock stays.
                let Some(pid) = holder.split(':').next().and_then(|p| p.parse().ok()) else {
                    return Ok(None);
                };
                Ok(Some(StaleRun {
                    job_id: r.get(0)?,
                    attempt: r.get(1)?,
                    pid,
                    heartbeat_at: r.get(3)?,
                    holder,
                }))
            })?;
            rows.filter_map(rusqlite::Result::transpose)
                .collect::<rusqlite::Result<_>>()?
        };
        let mut recovered = Vec::new();
        for run in candidates.into_iter().filter(|r| is_gone(r)) {
            let tx = self
                .conn
                .transaction_with_behavior(TransactionBehavior::Immediate)?;
            // Nothing may have changed while `is_gone` looked.
            let unchanged: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM runs r JOIN jobs j ON j.id = r.job_id WHERE r.job_id = ?1 AND r.holder = ?2
                 AND r.heartbeat_at = ?3 AND r.ended_at IS NULL AND j.state IN ('launching','building'))",
                params![run.job_id, run.holder, run.heartbeat_at],
                |r| r.get(0),
            )?;
            if unchanged {
                transition(
                    &tx,
                    &self.holder,
                    run.job_id,
                    Event::Fail(FailReason::RunnerStopped),
                    now,
                )?;
                tx.commit()?;
                recovered.push(run.job_id);
            }
        }
        if !recovered.is_empty() {
            self.export();
        }
        Ok(recovered)
    }

    /// Writes a commit id or comment number against a job.
    pub fn mark(&mut self, job_id: i64, mark: Mark, value: &str, now: i64) -> Result<()> {
        let plain = !value.is_empty()
            && value.len() <= 64
            && value.bytes().all(|b| b.is_ascii_alphanumeric());
        if !plain {
            return Err(Error::Invalid("mark"));
        }
        self.conn.execute(
            "INSERT INTO marks (job_id, kind, value, at) VALUES (?1,?2,?3,?4)",
            params![job_id, mark.code(), value, now],
        )?;
        Ok(())
    }

    /// Oldest first.
    pub fn marks(&self, job_id: i64, mark: Mark) -> Result<Vec<String>> {
        let mut q = self
            .conn
            .prepare("SELECT value FROM marks WHERE job_id = ?1 AND kind = ?2 ORDER BY id")?;
        let rows = q.query_map(params![job_id, mark.code()], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Audits a write the runner is about to make outside its database. Written first, so a restart can
    /// tell what may have happened.
    pub fn audit_write(&mut self, job_id: i64, action: &'static str, now: i64) -> Result<()> {
        let job = load_job(&self.conn, job_id)?;
        let state = job.state.code();
        self.conn.execute(
            "INSERT INTO audit (at, action, job_id, repo, from_state, to_state) VALUES (?1,?2,?3,?4,?5,?5)",
            params![now, action, job_id, job.repository, state],
        )?;
        Ok(())
    }

    /// Stores why nothing is launched in a repository, or clears it. `reason` is a fixed text.
    pub fn set_pause(
        &mut self,
        repository: &str,
        reason: Option<&'static str>,
        now: i64,
    ) -> Result<()> {
        match reason {
            Some(reason) => self.conn.execute(
                "INSERT INTO pauses (repo, reason, at) VALUES (?1,?2,?3)
                 ON CONFLICT (repo) DO UPDATE SET reason = ?2, at = ?3 WHERE reason <> ?2",
                params![repository, reason, now],
            )?,
            None => self
                .conn
                .execute("DELETE FROM pauses WHERE repo = ?1", [repository])?,
        };
        Ok(())
    }

    /// Each paused repository and why.
    pub fn pauses(&self) -> Result<Vec<(String, String)>> {
        let mut q = self
            .conn
            .prepare("SELECT repo, reason FROM pauses ORDER BY repo")?;
        let rows = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The tracker file of the job's last approval.
    pub fn tracker_file(&self, job_id: i64) -> Result<String> {
        self.conn
            .query_row(
                "SELECT tracker_file FROM approvals WHERE job_id = ?1 ORDER BY id DESC LIMIT 1",
                [job_id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(Error::NoSuchJob)
    }

    pub(crate) fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// What all the job's turns have used so far, over every attempt.
    pub fn spent(&self, job_id: i64) -> Result<Spent> {
        Ok(self.conn.query_row(
            "SELECT COALESCE(SUM(u.input_tokens),0), COALESCE(SUM(u.output_tokens),0),
             COALESCE(SUM(u.cache_creation_tokens),0), COALESCE(SUM(u.cache_read_tokens),0),
             COALESCE(SUM(u.turns),0), COALESCE(SUM(u.duration_ms),0),
             COALESCE(SUM(u.estimated_usd_micros),0), COALESCE(SUM(u.unpriced_turns),0)
             FROM usage u JOIN runs r ON r.id = u.run_id WHERE r.job_id = ?1",
            [job_id],
            |r| {
                // The counters are never negative unless edited by hand.
                let n = |i| r.get::<_, i64>(i).map(|v| u64::try_from(v).unwrap_or(0));
                Ok(Spent {
                    tokens: Tokens {
                        input: n(0)?,
                        output: n(1)?,
                        cache_creation: n(2)?,
                        cache_read: n(3)?,
                    },
                    turns: n(4)?,
                    duration: Duration::from_millis(n(5)?),
                    charged_usd_micros: n(6)?,
                    unpriced_turns: r.get(7)?,
                })
            },
        )?)
    }

    /// The id of the job's open run, if this process holds it.
    pub(crate) fn held_run(&self, job_id: i64) -> Result<i64> {
        self.conn
            .query_row(
                "SELECT id FROM runs WHERE job_id = ?1 AND holder = ?2 AND ended_at IS NULL",
                params![job_id, self.holder],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(Error::NotHolder)
    }

    /// Adds to a run's counters. Spent is spent, so this is accepted for a run that has since ended or
    /// been taken over; adding, not overwriting, means neither side can lose the other's figures.
    pub(crate) fn add_usage(&mut self, run_id: i64, add: &Spent, now: i64) -> Result<()> {
        // SQLite's integers are signed.
        let n = |v: u64| i64::try_from(v).unwrap_or(i64::MAX);
        let t = add.tokens;
        self.conn.execute(
            "INSERT INTO usage (run_id, input_tokens, output_tokens, cache_creation_tokens, cache_read_tokens,
             turns, duration_ms, estimated_usd_micros, unpriced_turns, updated_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,MAX(?9,0),?10)
             ON CONFLICT(run_id) DO UPDATE SET
             input_tokens = input_tokens + ?2, output_tokens = output_tokens + ?3,
             cache_creation_tokens = cache_creation_tokens + ?4, cache_read_tokens = cache_read_tokens + ?5,
             turns = turns + ?6, duration_ms = duration_ms + ?7,
             estimated_usd_micros = COALESCE(estimated_usd_micros,0) + ?8,
             unpriced_turns = MAX(unpriced_turns + ?9, 0), updated_at = ?10",
            params![
                run_id,
                n(t.input),
                n(t.output),
                n(t.cache_creation),
                n(t.cache_read),
                n(add.turns),
                n(u64::try_from(add.duration.as_millis()).unwrap_or(u64::MAX)),
                n(add.charged_usd_micros),
                add.unpriced_turns,
                now
            ],
        )?;
        // Time alone changes nothing in the ledger files.
        if t != Tokens::default() {
            self.export();
        }
        Ok(())
    }

    /// The agent tool's session id of a run.
    pub(crate) fn set_session(&mut self, run_id: i64, session_id: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE runs SET session_id = ?2 WHERE id = ?1",
            params![run_id, session_id],
        )?;
        Ok(())
    }

    /// Writes down that an agent turn of the run starts. The id is for [`Store::name_model`].
    pub(crate) fn begin_turn(
        &mut self,
        run_id: i64,
        step: TurnStep,
        tool: &str,
        now: i64,
    ) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO turns (run_id, started_at, step, tool) VALUES (?1,?2,?3,?4)",
            params![run_id, now, step.code(), tool],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// The agent of the turn could not be started, so there was no turn.
    pub(crate) fn forget_turn(&mut self, turn_id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM turns WHERE id = ?1", [turn_id])?;
        Ok(())
    }

    /// The model the turn's agent named, or none when that is not a model's name.
    pub(crate) fn name_model(&mut self, turn_id: i64, model: &str) -> Result<()> {
        let model = Some(model).filter(|m| is_model_name(m));
        self.conn.execute(
            "UPDATE turns SET model = ?2 WHERE id = ?1",
            params![turn_id, model],
        )?;
        Ok(())
    }

    /// Every agent turn of a job, oldest first. A step this version does not know is an error.
    pub fn turns(&self, job_id: i64) -> Result<Vec<Turn>> {
        let mut q = self.conn.prepare(
            "SELECT r.attempt, t.started_at, t.step, t.tool, t.model
             FROM turns t JOIN runs r ON r.id = t.run_id WHERE r.job_id = ?1 ORDER BY t.id",
        )?;
        let rows = q.query_map([job_id], |r| {
            let step = r.get::<_, Option<String>>(2)?.map(|code| {
                TurnStep::from_code(&code).ok_or_else(|| {
                    rusqlite::Error::FromSqlConversionFailure(2, Type::Text, "turn step".into())
                })
            });
            Ok(Turn {
                attempt: r.get(0)?,
                started_at: r.get(1)?,
                step: step.transpose()?,
                tool: r.get(3)?,
                model: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// What the events and turns say of each job that has any.
    pub fn facts(&self) -> Result<BTreeMap<i64, JobFacts>> {
        let mut all: BTreeMap<i64, JobFacts> = BTreeMap::new();
        let mut q = self
            .conn
            .prepare("SELECT job_id, event, from_state, to_state FROM job_events ORDER BY id")?;
        let mut rows = q.query([])?;
        while let Some(r) = rows.next()? {
            let of = all.entry(r.get(0)?).or_default();
            let event: String = r.get(1)?;
            of.further_turns += u32::from(event == Event::FixRequested.code());
            let from = r.get::<_, Option<String>>(2)?.map(state_col).transpose()?;
            // one stop can follow another: a failed job that needs a decision stopped where it failed
            if !state_col(r.get(3)?)?.is_stopped() {
                of.stopped_at = None;
            } else if from.is_some_and(|s| !s.is_stopped()) {
                of.stopped_at = from;
            }
        }
        let mut q = self.conn.prepare(
            "SELECT r.job_id, t.tool, t.model FROM turns t JOIN runs r ON r.id = t.run_id ORDER BY t.id",
        )?;
        let mut rows = q.query([])?;
        while let Some(r) = rows.next()? {
            let of = all.entry(r.get(0)?).or_default();
            (of.tool, of.model) = (r.get(1)?, r.get(2)?);
        }
        Ok(all)
    }

    /// Tokens and agent time of every job that has either.
    pub fn usage(&self) -> Result<Vec<JobUsage>> {
        let mut all: BTreeMap<i64, JobUsage> = BTreeMap::new();
        fn entry(all: &mut BTreeMap<i64, JobUsage>, job_id: i64) -> &mut JobUsage {
            all.entry(job_id).or_insert(JobUsage {
                job_id,
                tokens: None,
                cache_read: None,
                seconds: None,
            })
        }
        let mut q = self.conn.prepare(
            "SELECT r.job_id, SUM(u.input_tokens + u.output_tokens + u.cache_creation_tokens), SUM(u.cache_read_tokens)
             FROM usage u JOIN runs r ON r.id = u.run_id GROUP BY r.job_id
             HAVING SUM(u.input_tokens + u.output_tokens + u.cache_creation_tokens + u.cache_read_tokens) > 0",
        )?;
        let mut rows = q.query([])?;
        while let Some(r) = rows.next()? {
            let e = entry(&mut all, r.get(0)?);
            e.tokens = Some(r.get::<_, i64>(1)?.max(0) as u64);
            e.cache_read = Some(r.get::<_, i64>(2)?.max(0) as u64);
        }
        // A recovered attempt stopped at some unknown time before it was noticed: count only up to its
        // last heartbeat, not the hours the runner was gone.
        let mut q = self.conn.prepare(
            "SELECT e.job_id, e.at, e.to_state, CASE WHEN e.reason = ?1 THEN
               (SELECT r.heartbeat_at FROM runs r WHERE r.job_id = e.job_id AND r.ended_at = e.at
                ORDER BY r.attempt DESC LIMIT 1) END
             FROM job_events e ORDER BY e.job_id, e.id",
        )?;
        let mut rows = q.query([FailReason::RunnerStopped.code()])?;
        // The job whose agent is at work, and since when.
        let mut since: Option<(i64, i64)> = None;
        while let Some(r) = rows.next()? {
            let (job, at): (i64, i64) = (r.get(0)?, r.get(1)?);
            let working = matches!(state_col(r.get(2)?)?, State::Launching | State::Building);
            match since {
                Some((j, start)) if j == job => {
                    if !working {
                        let e = entry(&mut all, job);
                        let end = r.get::<_, Option<i64>>(3)?.map_or(at, |beat| beat.min(at));
                        let spent = end.saturating_sub(start).max(0) as u64;
                        e.seconds = Some(e.seconds.unwrap_or(0).saturating_add(spent));
                        since = None;
                    }
                }
                _ => since = working.then_some((job, at)),
            }
        }
        Ok(all.into_values().collect())
    }

    /// Keeps the ledger files in step. The database is the record, so a file that cannot be written only
    /// leaves the view stale; `project-runner export` reports why.
    fn export(&self) {
        let _ = crate::ledger_export::write(self, &self.data_dir);
    }

    pub fn job(&self, id: i64) -> Result<Job> {
        load_job(&self.conn, id)
    }

    pub fn jobs(&self) -> Result<Vec<Job>> {
        let mut q = self
            .conn
            .prepare(&format!("SELECT {JOB_COLUMNS} FROM jobs ORDER BY id"))?;
        let rows = q.query_map([], job_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Jobs that hold a run lock. A job merged while it was parked or failed holds none.
    pub fn running(&self) -> Result<u32> {
        Ok(self
            .conn
            .query_row("SELECT COUNT(*) FROM run_locks", [], |r| r.get(0))?)
    }

    pub fn events(&self, job_id: i64) -> Result<Vec<JobEvent>> {
        let mut q = self.conn.prepare("SELECT at, event, from_state, to_state, reason FROM job_events WHERE job_id = ?1 ORDER BY id")?;
        let rows = q.query_map([job_id], |r| {
            Ok(JobEvent {
                at: r.get(0)?,
                event: r.get(1)?,
                from: r.get::<_, Option<String>>(2)?.map(state_col).transpose()?,
                to: state_col(r.get(3)?)?,
                reason: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Writes down what the owner did that is not a change to one job: the global stop and pauses.
    /// Such a line has no job, state or, for the global stop, repository.
    pub fn record_owner_action(
        &mut self,
        action: &'static str,
        repository: Option<&str>,
        now: i64,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT INTO audit (at, action, job_id, repo, to_state) VALUES (?1,?2,0,?3,'')",
            params![now, action, repository.unwrap_or_default()],
        )?;
        Ok(())
    }

    /// The newest `max` lines of the audit log, newest first.
    pub fn latest_audit(&self, max: usize) -> Result<Vec<LogLine>> {
        let mut q = self.conn.prepare(
            "SELECT id, at, action, job_id, repo, to_state, reason FROM audit ORDER BY id DESC LIMIT ?1",
        )?;
        let text = |s: String| (!s.is_empty()).then_some(s);
        let rows = q.query_map([i64::try_from(max).unwrap_or(i64::MAX)], |r| {
            Ok(LogLine {
                id: r.get(0)?,
                at: r.get(1)?,
                action: r.get(2)?,
                job_id: Some(r.get(3)?).filter(|id| *id > 0),
                repository: text(r.get(4)?),
                to: text(r.get(5)?),
                reason: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The changes to jobs, oldest first.
    pub fn audit(&self) -> Result<Vec<AuditEntry>> {
        let mut q = self.conn.prepare(
            "SELECT id, at, action, job_id, repo, to_state, reason FROM audit WHERE job_id > 0 ORDER BY id",
        )?;
        let rows = q.query_map([], |r| {
            Ok(AuditEntry {
                id: r.get(0)?,
                at: r.get(1)?,
                action: r.get(2)?,
                job_id: r.get(3)?,
                repository: r.get(4)?,
                to: state_col(r.get(5)?)?,
                reason: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_first_version_database_is_migrated_and_keeps_its_jobs() {
        let d = tempfile::tempdir().unwrap();
        fs::write(
            settings::settings_file(d.path()),
            r#"{"enabled":true,"repositories":["o/a"]}"#,
        )
        .unwrap();
        let path = database_file(d.path());
        let old = Connection::open(&path).unwrap();
        old.execute_batch(MIGRATIONS[0]).unwrap();
        old.execute_batch(&format!(
            "PRAGMA application_id={APPLICATION_ID}; PRAGMA user_version=1;
             INSERT INTO jobs (repo, item_id, state, created_at, updated_at) VALUES ('o/a','i1','queued',1,1);"
        ))
        .unwrap();
        drop(old);
        let mut store = Store::open(d.path()).unwrap();
        assert_eq!(store.jobs().unwrap().len(), 1);
        store.mark(1, Mark::Pushed, "abc123", 2).unwrap();
        assert!(store.mark(1, Mark::Pushed, "not a commit", 2).is_err());
        store.set_pause("o/a", Some("a reason"), 2).unwrap();
        assert_eq!(store.pauses().unwrap().len(), 1);
        store.set_pause("o/a", None, 3).unwrap();
        assert!(store.pauses().unwrap().is_empty());
    }

    #[test]
    fn a_run_from_before_the_tool_was_kept_has_none() {
        let mut conn = Connection::open_in_memory().unwrap();
        for m in &MIGRATIONS[..4] {
            conn.execute_batch(m).unwrap();
        }
        conn.execute_batch(&format!(
            "PRAGMA application_id={APPLICATION_ID}; PRAGMA user_version=4;
             INSERT INTO jobs (repo, item_id, state, created_at, updated_at) VALUES ('o/a','i1','building',1,1);
             INSERT INTO runs (job_id, attempt, holder, started_at, heartbeat_at) VALUES (1,1,'h',1,1);"
        ))
        .unwrap();
        migrate(&mut conn).unwrap();
        let store = Store::new(conn, Path::new(""));
        assert!(store.facts().unwrap().is_empty());
    }

    #[test]
    fn the_facts_say_where_a_job_stopped_and_what_ran() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(&format!(
            "{} PRAGMA application_id={APPLICATION_ID}; PRAGMA user_version=1;",
            MIGRATIONS[0]
        ))
        .unwrap();
        migrate(&mut conn).unwrap();
        conn.execute_batch(
            "INSERT INTO jobs (repo, item_id, state, created_at, updated_at) VALUES ('o/a','i1','queued',1,1);
             INSERT INTO runs (job_id, attempt, holder, started_at, heartbeat_at) VALUES (1,1,'h',1,1), (1,2,'h',2,2);",
        )
        .unwrap();
        let mut store = Store::new(conn, Path::new(""));
        let say = |store: &Store, event: Event, from: Option<State>, to: State| {
            store
                .conn
                .execute(
                    "INSERT INTO job_events (job_id, at, event, from_state, to_state) VALUES (1,1,?1,?2,?3)",
                    params![event.code(), from.map(State::code), to.code()],
                )
                .unwrap();
            store.facts().unwrap()[&1].clone()
        };
        use State as S;
        let park = Event::Park;
        assert_eq!(
            say(&store, park, Some(S::Queued), S::Parked).stopped_at,
            Some(S::Queued)
        );
        assert_eq!(
            say(&store, Event::Requeue, Some(S::Parked), S::Queued).stopped_at,
            None
        );
        let fix = say(
            &store,
            Event::FixRequested,
            Some(S::ChecksRunning),
            S::Building,
        );
        assert_eq!((fix.further_turns, fix.stopped_at), (1, None));
        let fail = Event::Fail(FailReason::AgentError);
        say(&store, fail, Some(S::Building), S::Failed);
        // it stopped where it failed, not at "failed"
        let decide = Event::NeedsDecision(crate::state::DecisionReason::CannotContinue);
        let stopped = say(&store, decide, Some(S::Failed), S::NeedsDecision);
        assert_eq!(stopped.stopped_at, Some(S::Building));
        assert_eq!((stopped.tool, stopped.model), (None, None));

        let ran = |store: &Store| {
            let f = store.facts().unwrap()[&1].clone();
            (f.tool.unwrap_or_default(), f.model)
        };
        let begin =
            |store: &mut Store, run, step, tool| store.begin_turn(run, step, tool, 5).unwrap();
        let first = begin(&mut store, 1, TurnStep::Build, "codex");
        store.name_model(first, "gpt-x").unwrap();
        assert_eq!(ran(&store), ("codex".into(), Some("gpt-x".into())));
        // the last turn counts, and has no model until its agent names one
        let second = begin(&mut store, 2, TurnStep::Build, "claude-code");
        assert_eq!(ran(&store), ("claude-code".into(), None));
        store.name_model(second, "claude-x[1m]").unwrap();
        let third = begin(&mut store, 2, TurnStep::FixChecks, "claude-code");
        assert_eq!(ran(&store).1, None);
        for odd in ["", "two words", "a\u{202e}b", &"x".repeat(101)] {
            store.name_model(third, "m").unwrap();
            store.name_model(third, odd).unwrap();
            assert_eq!(ran(&store).1, None, "{odd}");
        }
        store.name_model(third, "claude-y").unwrap();
        // each turn keeps its own line
        let turn = |attempt, step, tool: &str, model: &str| Turn {
            attempt,
            started_at: 5,
            step: Some(step),
            tool: tool.into(),
            model: Some(model.into()),
        };
        assert_eq!(
            store.turns(1).unwrap(),
            [
                turn(1, TurnStep::Build, "codex", "gpt-x"),
                turn(2, TurnStep::Build, "claude-code", "claude-x[1m]"),
                turn(2, TurnStep::FixChecks, "claude-code", "claude-y"),
            ]
        );
        assert!(store.turns(2).unwrap().is_empty());
        // a step from a newer version is not taken for one of these
        store
            .conn
            .execute("UPDATE turns SET step = 'other' WHERE id = ?1", [third])
            .unwrap();
        assert!(store.turns(1).is_err());
    }

    #[test]
    fn what_a_run_kept_of_its_last_turn_becomes_a_turn() {
        let mut conn = Connection::open_in_memory().unwrap();
        for m in &MIGRATIONS[..5] {
            conn.execute_batch(m).unwrap();
        }
        conn.execute_batch(&format!(
            "PRAGMA application_id={APPLICATION_ID}; PRAGMA user_version=5;
             INSERT INTO jobs (repo, item_id, state, created_at, updated_at) VALUES ('o/a','i1','building',1,1);
             INSERT INTO runs (job_id, attempt, holder, started_at, heartbeat_at, tool, model)
             VALUES (1,1,'h',3,3,NULL,NULL), (1,2,'h',4,4,'claude-code','claude-x');"
        ))
        .unwrap();
        migrate(&mut conn).unwrap();
        let store = Store::new(conn, Path::new(""));
        let kept = Turn {
            attempt: 2,
            started_at: 4,
            step: None,
            tool: "claude-code".into(),
            model: Some("claude-x".into()),
        };
        assert_eq!(store.turns(1).unwrap(), [kept]);
        let facts = store.facts().unwrap()[&1].clone();
        assert_eq!(facts.tool.as_deref(), Some("claude-code"));
        assert_eq!(facts.model.as_deref(), Some("claude-x"));
    }

    #[test]
    fn a_database_without_the_new_counters_is_migrated() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(MIGRATIONS[0]).unwrap();
        conn.execute_batch(&format!(
            "PRAGMA application_id={APPLICATION_ID}; PRAGMA user_version=1;"
        ))
        .unwrap();
        migrate(&mut conn).unwrap();
        assert_eq!(version(&conn).unwrap(), MIGRATIONS.len());
        conn.prepare("SELECT duration_ms, unpriced_turns FROM usage")
            .unwrap();
    }

    #[test]
    fn marks_written_before_auto_merge_are_kept() {
        let mut conn = Connection::open_in_memory().unwrap();
        for m in &MIGRATIONS[..3] {
            conn.execute_batch(m).unwrap();
        }
        conn.execute_batch(&format!(
            "PRAGMA application_id={APPLICATION_ID}; PRAGMA user_version=3;
             INSERT INTO jobs (repo, item_id, state, created_at, updated_at) VALUES ('o/a','i1','queued',1,1);
             INSERT INTO marks (job_id, kind, value, at) VALUES (1,'pushed','abc',1);"
        ))
        .unwrap();
        migrate(&mut conn).unwrap();
        conn.execute_batch(
            "INSERT INTO marks (job_id, kind, value, at) VALUES (1,'automerge','abc',2);",
        )
        .unwrap();
        let kept: i64 = conn
            .query_row("SELECT COUNT(*) FROM marks", [], |r| r.get(0))
            .unwrap();
        assert_eq!(kept, 2);
    }

    #[test]
    fn a_database_from_before_the_merge_loop_gains_its_tables() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(MIGRATIONS[0]).unwrap();
        conn.execute_batch(MIGRATIONS[1]).unwrap();
        conn.execute_batch(&format!(
            "PRAGMA application_id={APPLICATION_ID}; PRAGMA user_version=2;"
        ))
        .unwrap();
        migrate(&mut conn).unwrap();
        assert_eq!(version(&conn).unwrap(), MIGRATIONS.len());
        conn.prepare("SELECT reason FROM pauses").unwrap();
        conn.prepare("SELECT value FROM marks").unwrap();
    }
}
