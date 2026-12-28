//! The merge loop (`docs/specs/lead-runner.md`, sections 4.3 and 5, phase C4): follow each job's pull request,
//! start a further agent turn for a failing required check or the owner's review comment, and start the next
//! queued job once the previous one is merged and the default branch is green. Launching pauses while the
//! default branch is not green, a job in the repository needs a decision, or the repository check refuses.
//!
//! **The runner never merges.** Its writes outside its own database and folders are the push of a job's
//! `queue/` branch ([`crate::worktree`]), the opening of its pull request and, only where the owner turned it
//! on, asking GitHub to auto-merge that pull request and withdrawing the request ([`crate::publish`]).
//! [`crate::auto_merge`] says when.
//!
//! Every agent turn goes through [`supervise::run_turn`], which holds it to the job's limits and the
//! global stop, records its usage and sends heartbeats, and is recorded in the live [`feed`]. The stop is
//! looked at again before each write that reaches outside the runner: commit, push and pull request.
//!
//! **The agent gets no shell** ([`JobSpec::shell`]): it edits files, and the runner commits them.
//!
//! **Only an agent with a tool allowlist is run** ([`Capabilities::tool_allowlist`]): one without it, such as
//! Codex or a generic ACP agent, can run any command, so nothing is launched with it and no further turn is
//! started.
//!
//! `project-runner run` runs it ([`crate::run`]).
//!
//! GitHub is read again on every pass that does anything; the event feed only says when to look. Text from
//! GitHub (check names, the logs of failed checks, review comments) goes to the agent as delimited data and is never stored.

use crate::adapter::{
    Adapter, AgentEvent, Capabilities, Containment, Error as AgentFailed, JobSpec, Outcome, Report,
    StopFlag, Timeouts,
};
use crate::approve::approved_text;
use crate::auto_merge;
use crate::check_log::{explain, Failed};
use crate::credentials::{CredentialStore, Token};
use crate::feed;
use crate::github::{GitHub, Reply};
use crate::preflight::{self, json, plain_branch, segment, Required, MAX_PAGES, PAGE};
use crate::publish::{self, NewPullRequest, Switch};
use crate::settings::{self, AutoMerge, Enabled, Run};
use crate::state::{DecisionReason, Event, FailReason, State, TurnStep, MAX_ATTEMPTS};
use crate::stop;
use crate::store::{self, database_file, Job, Mark, StaleRun, Store};
use crate::supervise::{self, TurnEnd};
use crate::worktree::{self, Identity, JobWorktree, Origin, Refused};
use project_core::events::{self, FeedState, PollStatus};
use project_core::model::{Branch, Item, Kind, Pr, Project, State as ItemState};
use project_core::queue::{
    branch_names_item, branch_text, build_queue_with, unfinished_dependency,
};
use project_core::runner_ledger::ledger_dir;
use project_core::starter::STARTER_LEAD_PATH;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::time::Instant;

/// With nothing new in the feed, GitHub is still read this often: review comments are not in the feed.
const RECONCILE_SECS: i64 = 300;
/// An agent turn whose runner was silent this long, and is gone, has failed.
const STALE_SECS: i64 = 300;
/// The most times auto-merge is asked for on one head.
const MAX_AUTO_MERGE_REQUESTS: usize = 3;
/// The most further turns one job gets, whatever asks for them.
pub(crate) const MAX_FIX_TURNS: usize = 4;
const MAX_FEEDBACK: usize = 6000;
const EARLIER_TURN: &str = "an earlier agent turn in this repository is still ending";
/// How far GitHub's clock and this machine's may differ.
const CLOCK_SKEW: i64 = 300;
/// A required check that reached one of these has failed. `cancelled` and `skipped` are "not yet".
const FAILED: &[&str] = &["failure", "timed_out", "action_required", "startup_failure"];

/// What the owner chose for the agents the loop starts.
#[derive(Debug, Clone)]
pub struct Config {
    pub identity: Identity,
    pub model: Option<String>,
    pub timeouts: Timeouts,
    pub max_usd: Option<f64>,
    /// The owner acknowledged that jobs are not contained.
    pub accept_not_contained: bool,
}

/// What the loop does to repositories: [`Local`] outside tests.
pub trait Workspace {
    fn create(
        &self,
        enabled: &Enabled,
        job: &Job,
        item_text: &str,
        token: &Token,
    ) -> Result<JobWorktree, Refused>;
    fn resume(
        &self,
        enabled: &Enabled,
        job: &Job,
        item_text: &str,
        token: &Token,
    ) -> Result<JobWorktree, Refused>;
    /// Commits what is left and pushes the job's branch; the pushed commit.
    fn publish(
        &self,
        enabled: &Enabled,
        job: &Job,
        worktree: &JobWorktree,
        identity: &Identity,
        token: &Token,
    ) -> Result<String, Refused>;
    fn open_pull_request(
        &self,
        enabled: &Enabled,
        pr: &NewPullRequest,
        token: &Token,
    ) -> Result<u32, Refused>;
    fn clean_up(&self, enabled: &Enabled, job: &Job, token: &Token) -> Result<(), Refused>;
    /// Turns GitHub's auto-merge on or off for the pull request with this node id.
    fn auto_merge(
        &self,
        enabled: &Enabled,
        repository: &str,
        id: &str,
        to: Switch,
        token: &Token,
    ) -> Result<(), Refused>;
    /// Whether no program is running in any of the job's worktrees.
    fn quiet(&self, job: &Job) -> bool;
}

/// The runner's clones in the app's data folder, and GitHub.
pub struct Local {
    pub data_dir: PathBuf,
}

impl Workspace for Local {
    fn create(
        &self,
        enabled: &Enabled,
        job: &Job,
        item: &str,
        token: &Token,
    ) -> Result<JobWorktree, Refused> {
        worktree::create(enabled, &self.data_dir, job, item, token)
    }
    fn resume(
        &self,
        enabled: &Enabled,
        job: &Job,
        item: &str,
        token: &Token,
    ) -> Result<JobWorktree, Refused> {
        let origin = Origin::github(&job.repository, token);
        worktree::resume_from(enabled, &self.data_dir, job, item, &origin)
    }
    fn publish(
        &self,
        enabled: &Enabled,
        job: &Job,
        wt: &JobWorktree,
        identity: &Identity,
        token: &Token,
    ) -> Result<String, Refused> {
        let origin = Origin::github(&job.repository, token);
        worktree::publish_from(enabled, &self.data_dir, job, wt, identity, &origin)
    }
    fn open_pull_request(
        &self,
        enabled: &Enabled,
        pr: &NewPullRequest,
        token: &Token,
    ) -> Result<u32, Refused> {
        publish::open(enabled, pr, token)
    }
    fn clean_up(&self, enabled: &Enabled, job: &Job, token: &Token) -> Result<(), Refused> {
        worktree::clean_up(enabled, &self.data_dir, job, token).map(|_| ())
    }
    fn auto_merge(
        &self,
        enabled: &Enabled,
        repository: &str,
        id: &str,
        to: Switch,
        token: &Token,
    ) -> Result<(), Refused> {
        publish::auto_merge(enabled, repository, id, to, token)
    }
    fn quiet(&self, job: &Job) -> bool {
        worktree::quiet(&self.data_dir, job)
    }
}

/// What the event feed says about a repository.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signal {
    /// Not due yet.
    Wait,
    /// Something happened, or the feed could not read everything.
    Changed,
    Unchanged,
    /// GitHub asked to wait. A rate limit is per account, so every repository waits.
    RateLimited,
}

pub trait Feed {
    fn poll(&mut self, repository: &str, now: i64) -> Signal;
}

/// The read-only feed of `project_core::events`, its state kept in memory. It reads with `gh`'s own sign-in;
/// nothing it reports is trusted for a decision.
#[derive(Default)]
pub struct EventFeed {
    pub options: events::Options,
    states: BTreeMap<String, FeedState>,
}

impl Feed for EventFeed {
    fn poll(&mut self, repository: &str, now: i64) -> Signal {
        let state = self.states.entry(repository.to_string()).or_default();
        let now = u64::try_from(now).unwrap_or(0);
        match events::poll(repository, state, now, &self.options) {
            Ok(p) => match p.status {
                PollStatus::NotDue => Signal::Wait,
                PollStatus::RateLimited => Signal::RateLimited,
                PollStatus::Polled if !p.events.is_empty() || !p.complete => Signal::Changed,
                PollStatus::Polled => Signal::Unchanged,
            },
            Err(_) => Signal::Changed,
        }
    }
}

/// An adapter whose turns are recorded in the job's live feed. The feed is for display only: the usage
/// that is counted is what [`supervise::run_turn`] writes.
struct Recorded<'a> {
    adapter: &'a (dyn Adapter + Sync),
    data_dir: &'a Path,
    job: &'a Job,
}

impl Adapter for Recorded<'_> {
    fn name(&self) -> &'static str {
        self.adapter.name()
    }
    fn capabilities(&self) -> Capabilities {
        self.adapter.capabilities()
    }
    fn containment(&self) -> Containment {
        self.adapter.containment()
    }
    fn run(
        &self,
        spec: &JobSpec,
        stop: &StopFlag,
        sink: &mut dyn FnMut(&AgentEvent),
    ) -> Result<Report, AgentFailed> {
        feed::run_recorded(self.adapter, self.data_dir, self.job, spec, stop, sink)
    }
}

/// Why nothing is launched in a repository. The text is stored and shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pause {
    DefaultRed,
    DefaultNotGreen,
    NeedsDecision,
    CheckRefused,
    Unreadable,
    MergedNotGreen,
    NotOurCommit,
    NoDefaultCheck,
    ParkedPullRequest,
    NoAllowlist,
}

impl Pause {
    pub fn reason(self) -> &'static str {
        match self {
            Pause::DefaultRed => "the default branch is red",
            Pause::DefaultNotGreen => "the default branch is not green yet",
            Pause::NeedsDecision => "a job needs a decision",
            Pause::CheckRefused => "the repository check refused",
            Pause::Unreadable => "GitHub cannot be read",
            Pause::MergedNotGreen => "a merged pull request's required checks are not green",
            Pause::NotOurCommit => "checks fail on a commit the runner did not push",
            Pause::NoDefaultCheck => "every required check is listed in pull_request_checks",
            Pause::ParkedPullRequest => "a parked job's pull request is still open",
            Pause::NoAllowlist => "the agent cannot be held to the allowed commands",
        }
    }
}

/// Something worth showing about one pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub repository: String,
    pub job: Option<i64>,
    pub what: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Colour {
    Green,
    /// The required checks that failed.
    Red(Vec<Failed>),
    Pending,
    Unknown,
}

/// Every entry of a commit's check runs or statuses. `None` when they cannot all be read.
fn listed(
    gh: &dyn GitHub,
    repo: &str,
    sha: &str,
    endpoint: &str,
    list: &str,
) -> Option<Vec<Value>> {
    let mut all = Vec::new();
    for page in 1..=MAX_PAGES {
        let url = format!("repos/{repo}/commits/{sha}/{endpoint}?per_page={PAGE}&page={page}");
        let body = json(gh, &url, "checks").ok()?;
        let entries = body[list].as_array()?;
        all.extend(entries.iter().cloned());
        if entries.len() < PAGE {
            return Some(all);
        }
    }
    None
}

/// The required checks on one commit. Green only when each of them concluded successfully; an empty list is
/// never green.
fn colour(gh: &dyn GitHub, repo: &str, sha: &str, required: &Required) -> Colour {
    let (Some(runs), Some(statuses)) = (
        listed(gh, repo, sha, "check-runs", "check_runs"),
        listed(gh, repo, sha, "status", "statuses"),
    ) else {
        return Colour::Unknown;
    };
    let mut failed = Vec::new();
    let mut pending = required.is_empty();
    for (context, app) in required {
        let mut results: Vec<Option<&str>> = runs
            .iter()
            .filter(|r| {
                r["name"] == context.as_str()
                    && app.is_none_or(|a| r["app"]["id"].as_i64() == Some(a))
            })
            .map(|r| r["conclusion"].as_str())
            .collect();
        // A status does not say which app sent it, so it cannot stand for a check bound to one.
        if app.is_none() {
            results.extend(
                statuses
                    .iter()
                    .filter(|s| s["context"] == context.as_str())
                    .map(|s| match s["state"].as_str() {
                        Some("error") => Some("failure"),
                        other => other,
                    }),
            );
        }
        if results.iter().flatten().any(|c| FAILED.contains(c)) {
            let red = runs.iter().filter(|r| {
                r["name"] == context.as_str()
                    && app.is_none_or(|a| r["app"]["id"].as_i64() == Some(a))
                    && r["conclusion"]
                        .as_str()
                        .is_some_and(|c| FAILED.contains(&c))
            });
            failed.push(Failed::new(context, red));
        } else if results.is_empty() || results.iter().any(|c| *c != Some("success")) {
            pending = true;
        }
    }
    if !failed.is_empty() {
        Colour::Red(failed)
    } else if pending {
        Colour::Pending
    } else {
        Colour::Green
    }
}

fn sha(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|s| matches!(s.len(), 40 | 64) && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_string)
}

/// A pull request as the runner reads it, only when it is the job's kind: same repository, default base.
struct PullState {
    merged: bool,
    closed: bool,
    head: String,
    /// GitHub's node id, when it gave one.
    id: Option<String>,
    /// Auto-merge is on, or it cannot be told that it is not.
    auto_merge: bool,
}

enum Looked {
    Ours(PullState),
    /// From a fork, or not into the default branch.
    Foreign,
    Unreadable,
}

fn same_repository(value: &Value, repo: &str) -> bool {
    value.as_str().is_some_and(|n| n.eq_ignore_ascii_case(repo))
}

/// A branch name as it is stored: hashed, because its words come from the item's text.
fn branch_mark(branch: &str) -> String {
    store::sha256(&[branch.as_bytes()])
}

/// An auto-merge mark: the pull request and the head, so that a job's next pull request starts clean.
fn merge_mark(number: u32, head: &str) -> String {
    format!("{number}x{}", head.get(..40).unwrap_or(head))
}

/// The auto-merge marks of one kind that belong to this pull request, oldest first.
fn merge_marks(store: &Store, job: i64, mark: Mark, number: u32) -> store::Result<Vec<String>> {
    let of = format!("{number}x");
    let mut all = store.marks(job, mark)?;
    all.retain(|m| m.starts_with(&of));
    Ok(all)
}

/// What the named reviewer wrote on a pull request that no agent turn was given yet.
struct Feedback {
    /// The comments a turn can be given: which mark, the id and the text.
    new: Vec<(Mark, u64, String)>,
    /// Something of theirs is not handled, or not all of it could be read.
    outstanding: bool,
}

/// Whether the job may still get a further turn.
fn turn_left(pass: &Pass, job: &Job) -> store::Result<bool> {
    let events = pass.store.events(job.id)?;
    let turns = events.iter().filter(|e| e.event == "fix requested");
    Ok(turns.count() < MAX_FIX_TURNS)
}

/// What a further turn is for, and what its agent is given.
#[derive(Clone, Copy)]
struct Further<'a> {
    step: TurnStep,
    why: &'a str,
}

/// What the loop knows about a repository during one pass.
struct Repo {
    name: String,
    branch: String,
    required: Required,
    /// The required checks that also run on the default branch.
    on_default: Required,
    main: Colour,
}

/// The approved tracker row and prompt, read from the default branch.
struct Approved {
    file: String,
    items: Vec<Item>,
    at: usize,
    prompt: String,
}

enum NotApproved {
    Unreadable,
    /// The row or the prompt is gone or changed.
    Changed,
}

/// Whether a process may still be alive. Where that cannot be told it is taken to be.
fn alive(pid: u32) -> bool {
    #[cfg(unix)]
    {
        let Ok(pid) = i32::try_from(pid) else {
            return true;
        };
        // SAFETY: signal 0 sends nothing; it only asks whether the process exists.
        pid <= 0
            || unsafe { libc::kill(pid, 0) } == 0
            || std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH)
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        true
    }
}

/// Whether the runner that started a turn is gone. This process works on one thing at a time and looks between turns, so a
/// turn it left open itself, because its end could not be written, is over as well.
fn gone(pid: u32) -> bool {
    pid == std::process::id() || !alive(pid)
}

/// What the agent of one job must not read: the database and settings, the socket's folder, and what the
/// runner keeps for every other job. Named one by one, never the data folder, which also holds the job's own clone. Only what exists
/// now is listed, so what another runner process makes during the turn is not.
pub fn deny_read(data_dir: &Path, job: &Job) -> Vec<PathBuf> {
    let database = database_file(data_dir);
    let mut all = vec![
        settings::settings_file(data_dir),
        database.clone(),
        runner_link::control_dir(data_dir),
        ledger_dir(data_dir),
    ];
    for suffix in ["-journal", "-wal", "-shm"] {
        let mut name = database.clone().into_os_string();
        name.push(suffix);
        all.push(name.into());
    }
    let clone = format!("j{}", job.id);
    let seal = format!("{clone}~seal");
    let (owner, name) = job.repository.split_once('/').unwrap_or_default();
    for (top, is_tree) in [("runner-clones", false), ("runner-worktrees", true)] {
        let root = data_dir.join(top);
        let owner_folder = root.join(owner);
        all.extend(others(&root, |n| n == owner));
        all.extend(others(&owner_folder, |n| n == name));
        all.extend(others(&owner_folder.join(name), |n| {
            if is_tree {
                worktree::is_of_job(n, job.id)
            } else {
                n == clone || n == seal
            }
        }));
    }
    all.extend(others(&data_dir.join("runner-scratch"), |n| n == clone));
    all
}

/// The entries of a folder that are not the job's own. A folder that is there but cannot be listed is denied
/// as a whole, which the adapter refuses when the job's own folders are inside.
fn others(folder: &Path, own: impl Fn(&str) -> bool) -> Vec<PathBuf> {
    let listed = std::fs::read_dir(folder).and_then(|d| d.collect::<std::io::Result<Vec<_>>>());
    match listed {
        Ok(entries) => {
            let mut all: Vec<PathBuf> = entries
                .into_iter()
                .filter(|e| !own(&e.file_name().to_string_lossy()))
                .map(|e| e.path())
                .collect();
            all.sort();
            all
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(_) => vec![folder.to_path_buf()],
    }
}

/// Seconds since 1970 of a time as GitHub writes it, `2026-01-31T12:00:00Z`.
fn unix_time(text: &str) -> Option<i64> {
    let b = text.as_bytes();
    let shape = b"0000-00-00T00:00:00Z";
    let fits = b.len() == shape.len()
        && b.iter().zip(shape).all(|(c, s)| match s {
            b'0' => c.is_ascii_digit(),
            s => c == s,
        });
    if !fits {
        return None;
    }
    let part = |at: std::ops::Range<usize>| text[at].parse::<i64>().ok();
    let (year, month, day) = (part(0..4)?, part(5..7)?, part(8..10)?);
    // Days from the civil date, counting years from March.
    let year = year - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468;
    Some(days * 86_400 + part(11..13)? * 3600 + part(14..16)? * 60 + part(17..19)?)
}

pub type Connect<'a> = dyn Fn(Token) -> Option<Box<dyn GitHub>> + 'a;

pub struct Runner<'a> {
    pub data_dir: PathBuf,
    pub config: Config,
    pub adapter: &'a (dyn Adapter + Sync),
    pub credentials: &'a dyn CredentialStore,
    pub connect: &'a Connect<'a>,
    pub workspace: &'a dyn Workspace,
    pub feed: &'a mut dyn Feed,
    /// When each repository was last read in full.
    pub seen: BTreeMap<String, i64>,
    /// The `run` part of the settings that `config` was made from. When it changes, nothing more is started with the old one.
    pub chosen: Option<Run>,
    /// Told each note at once: a pass can take hours.
    pub tell: &'a dyn Fn(&Note),
}

/// One pass over everything.
struct Pass<'p> {
    store: &'p mut Store,
    enabled: Enabled,
    gh: Box<dyn GitHub>,
    token: Token,
    now: i64,
    stop: &'p StopFlag,
    /// Whether the agent can be held to the commands it is allowed.
    allowlisted: bool,
    notes: Vec<Note>,
    tell: &'p dyn Fn(&Note),
}

impl Pass<'_> {
    fn note(&mut self, repo: &str, job: Option<i64>, what: impl Into<String>) {
        let note = Note {
            repository: repo.to_string(),
            job,
            what: what.into(),
        };
        (self.tell)(&note);
        self.notes.push(note);
    }

    /// Applies an event; a refusal is noted, not fatal: the next pass looks again.
    fn apply(&mut self, job: &Job, event: Event) -> Option<Job> {
        match self.store.apply(job.id, event, self.now) {
            Ok(job) => {
                self.note(&job.repository, Some(job.id), job.state.code());
                Some(job)
            }
            Err(e) => {
                self.note(&job.repository, Some(job.id), e.to_string());
                None
            }
        }
    }

    fn jobs(&self, repo: &str) -> store::Result<Vec<Job>> {
        let mut jobs = self.store.jobs()?;
        jobs.retain(|j| j.repository == repo);
        Ok(jobs)
    }

    fn pull(&self, repo: &str, branch: &str, number: u32) -> Looked {
        let url = format!("repos/{repo}/pulls/{number}");
        let Ok(v) = json(self.gh.as_ref(), &url, "a pull request") else {
            return Looked::Unreadable;
        };
        let (Some(merged), Some(state), Some(head), Some(base)) = (
            v["merged"].as_bool(),
            v["state"].as_str(),
            sha(&v["head"]["sha"]),
            v["base"]["ref"].as_str(),
        ) else {
            return Looked::Unreadable;
        };
        if !same_repository(&v["head"]["repo"]["full_name"], repo) || base != branch {
            return Looked::Foreign;
        }
        Looked::Ours(PullState {
            merged,
            closed: state == "closed",
            head,
            id: v["node_id"].as_str().map(str::to_string),
            auto_merge: v.get("auto_merge").is_none_or(|a| !a.is_null()),
        })
    }

    /// The default branch's name, required checks and colour.
    fn repository(&self, name: &str) -> Option<Repo> {
        let gh = self.gh.as_ref();
        let info = json(gh, &format!("repos/{name}"), "the repository").ok()?;
        if !same_repository(&info["full_name"], name) {
            return None;
        }
        let branch = info["default_branch"]
            .as_str()
            .filter(|b| plain_branch(b))?
            .to_string();
        let required = preflight::required(gh, name, &branch).ok()?;
        let url = format!("repos/{name}/branches/{branch}");
        let head = sha(&json(gh, &url, "the default branch").ok()?["commit"]["sha"])?;
        let mut on_default = required.clone();
        on_default.retain(|(c, _)| !self.enabled.pull_request_check(name, c));
        let main = colour(gh, name, &head, &on_default);
        Some(Repo {
            name: name.to_string(),
            branch,
            required,
            on_default,
            main,
        })
    }
}

impl Runner<'_> {
    /// Whether the settings still hold what [`Config`] was made from, such as the owner's word that jobs are not contained.
    fn as_chosen(&self, enabled: &Enabled) -> bool {
        self.chosen
            .as_ref()
            .is_none_or(|c| enabled.run() == Some(c))
    }

    /// One pass: follow pull requests, settle merged jobs, start further turns, and launch the next job where
    /// nothing pauses the repository. Blocks while an agent works.
    pub fn tick(
        &mut self,
        store: &mut Store,
        now: i64,
        stop: &StopFlag,
    ) -> store::Result<Vec<Note>> {
        // Read again each time, so turning the runner off takes effect at once.
        let enabled = settings::load(&self.data_dir).map_err(store::Error::Off)?;
        let repositories: Vec<String> = enabled.repositories().map(str::to_string).collect();
        let token = self.credentials.get().ok().flatten();
        let Some((token, gh)) = token.and_then(|t| Some((t.clone(), (self.connect)(t)?))) else {
            let note = Note {
                repository: String::new(),
                job: None,
                what: "no token or no gh program, so nothing is read".into(),
            };
            (self.tell)(&note);
            return Ok(vec![note]);
        };
        let mut pass = Pass {
            store,
            enabled,
            gh,
            token,
            now,
            stop,
            allowlisted: self.adapter.capabilities().tool_allowlist,
            notes: Vec::new(),
            tell: self.tell,
        };
        let mut due = Vec::new();
        let mut limited = false;
        for name in &repositories {
            match self.feed.poll(name, now) {
                Signal::RateLimited => {
                    pass.note(name, None, "GitHub asked to wait");
                    limited = true;
                    break;
                }
                Signal::Wait => {}
                Signal::Unchanged
                    if self
                        .seen
                        .get(name)
                        .is_some_and(|at| now - at < RECONCILE_SECS) => {}
                Signal::Changed | Signal::Unchanged => due.push(name.clone()),
            }
        }
        if !limited {
            self.recover(&mut pass, &repositories)?;
        }
        // Not left to the feed: a stop or a pause must withdraw a request whether or not anything happened,
        // and when GitHub asked to wait.
        for name in &repositories {
            if pass.stop.is_stopped()
                || supervise::halted(&self.data_dir, name)
                || stop::is_paused(&self.data_dir, name)
            {
                self.withdraw_all(&mut pass, name)?;
            }
        }
        if limited {
            return Ok(pass.notes);
        }
        for name in due {
            if pass.stop.is_stopped() {
                break;
            }
            // A turn in an earlier repository can take hours: what the owner turned off since is left alone.
            pass.enabled = match settings::load(&self.data_dir) {
                Ok(enabled) if enabled.allows(&name) && self.as_chosen(&enabled) => enabled,
                _ => continue,
            };
            self.seen.insert(name.clone(), now);
            self.reconcile(&mut pass, &name)?;
        }
        Ok(pass.notes)
    }

    /// Records pull requests a runner opened and never wrote down, then fails the turns of runners that are
    /// gone. In that order, so a job that already has its pull request is not run again.
    fn recover(&self, pass: &mut Pass, repositories: &[String]) -> store::Result<()> {
        for name in repositories {
            let lost: Vec<Job> = pass
                .jobs(name)?
                .into_iter()
                .filter(|j| {
                    j.attempts > 0
                        && !j.merged
                        && j.pr.is_none_or(|p| p.closed)
                        && matches!(
                            j.state,
                            State::Building | State::Failed | State::NeedsDecision | State::Parked
                        )
                })
                .collect();
            if lost.is_empty() {
                continue;
            }
            let info = json(pass.gh.as_ref(), &format!("repos/{name}"), "the repository");
            let Some(branch) = info
                .ok()
                .and_then(|i| i["default_branch"].as_str().map(str::to_string))
            else {
                continue;
            };
            let url =
                format!("repos/{name}/pulls?state=all&sort=created&direction=desc&per_page={PAGE}");
            let Ok(Value::Array(pulls)) = json(pass.gh.as_ref(), &url, "pull requests") else {
                continue;
            };
            for job in lost {
                // Only a branch this database saw pushed, on a pull request no older than the job: job ids
                // alone repeat in a new database and on another machine.
                let pushed = pass.store.marks(job.id, Mark::Branch)?;
                let found = pulls.iter().find_map(|p| {
                    let number = u32::try_from(p["number"].as_u64()?).ok()?;
                    let ours = same_repository(&p["head"]["repo"]["full_name"], name)
                        && p["base"]["ref"] == branch.as_str()
                        && p["head"]["ref"]
                            .as_str()
                            .is_some_and(|r| pushed.contains(&branch_mark(r)))
                        && p["created_at"]
                            .as_str()
                            .and_then(unix_time)
                            .is_some_and(|at| at >= job.created_at - CLOCK_SKEW)
                        && job.pr.is_none_or(|old| number > old.number);
                    ours.then_some(number)
                });
                let Some(number) = found else {
                    continue;
                };
                let workspace = self.workspace;
                let gone = |run: &StaleRun| gone(run.pid) && workspace.quiet(&job);
                match pass.store.recover_pr(job.id, number, pass.now, gone) {
                    Ok(_) => pass.note(name, Some(job.id), "found its pull request"),
                    Err(e) => pass.note(name, Some(job.id), e.to_string()),
                }
            }
        }
        let jobs = pass.store.jobs()?;
        let workspace = self.workspace;
        let gone = |run: &StaleRun| {
            gone(run.pid)
                && jobs
                    .iter()
                    .find(|j| j.id == run.job_id)
                    .is_some_and(|j| workspace.quiet(j))
        };
        for id in pass
            .store
            .recover_stale(pass.now - STALE_SECS, pass.now, gone)?
        {
            if let Some(job) = jobs.iter().find(|j| j.id == id) {
                pass.note(&job.repository, Some(id), "its runner was gone");
            }
        }
        Ok(())
    }

    fn reconcile(&self, pass: &mut Pass, name: &str) -> store::Result<()> {
        let unreadable = |pass: &mut Pass| {
            pass.note(name, None, Pause::Unreadable.reason());
            pass.store
                .set_pause(name, Some(Pause::Unreadable.reason()), pass.now)
        };
        let Some(mut repo) = pass.repository(name) else {
            self.withdraw_all(pass, name)?;
            return unreadable(pass);
        };
        // A merge may have happened after the default branch was read: its colour is then the one from
        // before the merge, which must neither finish the job nor start the next one.
        if self.follow(pass, &repo)? {
            let Some(after) = pass.repository(name) else {
                self.withdraw_all(pass, name)?;
                return unreadable(pass);
            };
            repo = after;
        }
        let unsettled = self.settle(pass, &repo)?;
        self.retry(pass, &repo)?;
        // Before anything that may run for hours: a request that no longer holds is withdrawn.
        self.auto_merge(pass, &repo, false)?;
        let mut pause = pause_of(pass, &repo)?;
        let mut not_ours = None;
        if pause.is_none() {
            not_ours = self.watch(pass, &repo)?;
            pause = pause_of(pass, &repo)?;
        }
        // Again, for what this pass changed: a state reached, a push made, a job that needs a decision.
        // A turn may have taken hours, so the settings and the default branch are read again first. Turned
        // off or taken off the list since: nothing more is done here, and nothing is sent.
        match settings::load(&self.data_dir) {
            Ok(enabled) if enabled.allows(name) && self.as_chosen(&enabled) => {
                pass.enabled = enabled
            }
            _ => {
                pass.note(
                    name,
                    None,
                    "the settings changed, so nothing more is done with the old ones",
                );
                return Ok(());
            }
        }
        if pass.enabled.auto_merge(name).is_some() {
            let Some(after) = pass.repository(name) else {
                self.withdraw_all(pass, name)?;
                return unreadable(pass);
            };
            repo = after;
            if pause.is_none() {
                pause = pause_of(pass, &repo)?;
            }
        }
        self.auto_merge(pass, &repo, true)?;
        if pause.is_none() {
            pause = self.launch_next(pass, &repo)?;
        }
        // What holds the repository without stopping the pass is still shown.
        let pause = pause.or(unsettled).or(not_ours);
        pass.store
            .set_pause(name, pause.map(Pause::reason), pass.now)
    }

    /// Every open pull request of a job in the repository.
    fn open_pulls(&self, pass: &mut Pass, name: &str) -> store::Result<Vec<(Job, u32)>> {
        Ok(pass
            .jobs(name)?
            .into_iter()
            .filter(|j| !j.merged && j.state != State::Done)
            .filter_map(|j| j.pr.filter(|p| !p.closed).map(|p| (j.clone(), p.number)))
            .collect())
    }

    /// Withdraws every auto-merge request the runner made in the repository.
    fn withdraw_all(&self, pass: &mut Pass, name: &str) -> store::Result<()> {
        for (job, number) in self.open_pulls(pass, name)? {
            self.withdraw(pass, name, &job, number)?;
        }
        Ok(())
    }

    /// Withdraws the runner's request on one pull request, if it made one. Needs only the pull request's
    /// id, so it also works for one that was retargeted. `false` when a request of the runner's may still be
    /// on.
    fn withdraw(&self, pass: &mut Pass, name: &str, job: &Job, number: u32) -> store::Result<bool> {
        if merge_marks(pass.store, job.id, Mark::AutoMerge, number)?.is_empty() {
            return Ok(true);
        }
        let url = format!("repos/{name}/pulls/{number}");
        let pull = json(pass.gh.as_ref(), &url, "a pull request").ok();
        let id = pull.as_ref().and_then(|p| p["node_id"].as_str());
        let on = pull
            .as_ref()
            .is_some_and(|p| p.get("auto_merge").is_none_or(|a| !a.is_null()));
        match id {
            Some(id) if on => self.switch_off(pass, name, job, number, id),
            Some(_) => Ok(true),
            None => {
                pass.note(
                    name,
                    Some(job.id),
                    "cannot read its pull request, so auto-merge may still be on",
                );
                Ok(false)
            }
        }
    }

    /// Audited first. Says whether GitHub took it. Sends nothing for a repository that is no longer listed.
    fn switch_off(
        &self,
        pass: &mut Pass,
        name: &str,
        job: &Job,
        number: u32,
        id: &str,
    ) -> store::Result<bool> {
        // Read again: a turn may have taken hours.
        if !settings::load(&self.data_dir).is_ok_and(|s| s.allows(name)) {
            pass.note(
                name,
                Some(job.id),
                "no longer on the runner's list, so auto-merge is left as it is",
            );
            return Ok(false);
        }
        pass.store
            .audit_write(job.id, "turn off auto-merge", pass.now)?;
        match self
            .workspace
            .auto_merge(&pass.enabled, name, id, Switch::Off, &pass.token)
        {
            Ok(()) => {
                if let Some(mark) = merge_marks(pass.store, job.id, Mark::AutoMerge, number)?.pop()
                {
                    pass.store
                        .mark(job.id, Mark::AutoMergeOff, &mark, pass.now)?;
                }
                pass.note(name, Some(job.id), "auto-merge turned off");
                Ok(true)
            }
            Err(why) => {
                pass.note(name, Some(job.id), why.0);
                Ok(false)
            }
        }
    }

    /// Why auto-merge must not be on for this pull request now.
    fn auto_merge_refused(
        &self,
        pass: &mut Pass,
        repo: &Repo,
        job: &Job,
        number: u32,
        head: &str,
        choice: &AutoMerge,
    ) -> store::Result<Option<String>> {
        let waiting = matches!(
            job.state,
            State::PrOpen | State::ChecksRunning | State::InReview
        );
        if !waiting {
            return Ok(Some("the job is not waiting for a merge".into()));
        }
        if pass.stop.is_stopped()
            || supervise::halted(&self.data_dir, &repo.name)
            || stop::is_paused(&self.data_dir, &repo.name)
        {
            return Ok(Some("the runner is stopped or paused".into()));
        }
        if let Some(pause) = pause_of(pass, repo)? {
            return Ok(Some(pause.reason().into()));
        }
        if pass
            .store
            .marks(job.id, Mark::Pushed)?
            .last()
            .map(String::as_str)
            != Some(head)
        {
            return Ok(Some(Pause::NotOurCommit.reason().into()));
        }
        let clearance =
            match preflight::check(&pass.enabled, &repo.name, self.credentials, self.connect) {
                Ok(c) => c,
                Err(refusal) => return Ok(Some(refusal.to_string())),
            };
        if let Err(why) = auto_merge::repository(&clearance, &repo.branch, choice) {
            return Ok(Some(why));
        }
        if let Err(why) = auto_merge::change(pass.gh.as_ref(), &repo.name, number) {
            return Ok(Some(why));
        }
        // Last, so it is as fresh as it can be: GitHub must not merge past what was not acted on.
        let Some(reviewer) = pass.enabled.reviewer(&repo.name).map(str::to_string) else {
            return Ok(None);
        };
        Ok(match self.feedback(pass, repo, job, number, &reviewer)? {
            None => Some("cannot read the reviewer's comments".into()),
            Some(f) if f.outstanding => Some("the reviewer's comments are not handled".into()),
            Some(_) => None,
        })
    }

    /// Withdraws the runner's request where something no longer holds and, with `may_ask`, turns auto-merge
    /// on where everything does. A request GitHub or the owner turned off is not made again for the same head.
    fn auto_merge(&self, pass: &mut Pass, repo: &Repo, may_ask: bool) -> store::Result<()> {
        let choice = pass.enabled.auto_merge(&repo.name).cloned();
        for (job, number) in self.open_pulls(pass, &repo.name)? {
            let asked = merge_marks(pass.store, job.id, Mark::AutoMerge, number)?;
            if asked.is_empty() && (choice.is_none() || !may_ask) {
                continue;
            }
            let Looked::Ours(pull) = pass.pull(&repo.name, &repo.branch, number) else {
                // Retargeted, or the default branch was renamed: the request must not stay.
                self.withdraw(pass, &repo.name, &job, number)?;
                continue;
            };
            if pull.merged || pull.closed {
                continue;
            }
            let Some(id) = pull.id else {
                pass.note(&repo.name, Some(job.id), "its pull request has no id");
                continue;
            };
            let refused = match &choice {
                Some(c) => self.auto_merge_refused(pass, repo, &job, number, &pull.head, c)?,
                None => Some("auto-merge is turned off in the settings".into()),
            };
            if pull.auto_merge {
                // What the owner turned on themselves is theirs.
                if let Some(why) = refused.filter(|_| !asked.is_empty()) {
                    pass.note(&repo.name, Some(job.id), why);
                    self.switch_off(pass, &repo.name, &job, number, &id)?;
                }
                continue;
            }
            let Some(choice) = choice.as_ref().filter(|_| may_ask) else {
                continue;
            };
            if let Some(why) = refused {
                pass.note(&repo.name, Some(job.id), format!("no auto-merge: {why}"));
                continue;
            }
            let key = merge_mark(number, &pull.head);
            let count = |all: &[String]| all.iter().filter(|m| **m == key).count();
            let requested = count(&asked);
            let withdrawn = count(&pass.store.marks(job.id, Mark::AutoMergeOff)?);
            if requested > withdrawn || requested >= MAX_AUTO_MERGE_REQUESTS {
                continue;
            }
            // The repository check takes a while: a stop, a pause or a change of the settings may have
            // arrived during it.
            if !settings::load(&self.data_dir).is_ok_and(|s| s.auto_merge(&repo.name).is_some())
                || pass.stop.is_stopped()
                || supervise::halted(&self.data_dir, &repo.name)
                || stop::is_paused(&self.data_dir, &repo.name)
            {
                continue;
            }
            // Written first, so a restart knows the request may have been made.
            pass.store
                .audit_write(job.id, "turn on auto-merge", pass.now)?;
            pass.store.mark(job.id, Mark::AutoMerge, &key, pass.now)?;
            let to = Switch::On {
                head: &pull.head,
                method: choice.method,
            };
            match self
                .workspace
                .auto_merge(&pass.enabled, &repo.name, &id, to, &pass.token)
            {
                Ok(()) => pass.note(&repo.name, Some(job.id), "auto-merge turned on"),
                // Also when the pull request can be merged already: merging it is the owner's.
                Err(why) => {
                    pass.store
                        .mark(job.id, Mark::AutoMergeOff, &key, pass.now)?;
                    pass.note(&repo.name, Some(job.id), why.0);
                }
            }
        }
        Ok(())
    }

    /// Merges and closes, for every recorded pull request that is not done with. Says whether a merge was
    /// newly seen.
    fn follow(&self, pass: &mut Pass, repo: &Repo) -> store::Result<bool> {
        let mut merged = false;
        for job in pass.jobs(&repo.name)? {
            let Some(pr) = job.pr else {
                continue;
            };
            if job.merged || job.state == State::Done {
                continue;
            }
            match pass.pull(&repo.name, &repo.branch, pr.number) {
                Looked::Ours(p) if p.merged => {
                    merged |= pass.apply(&job, Event::Merged).is_some();
                }
                Looked::Ours(p) if p.closed && !pr.closed => {
                    pass.apply(&job, Event::ClosedUnmerged);
                }
                Looked::Ours(_) => {}
                Looked::Foreign if job.state != State::NeedsDecision => {
                    pass.apply(&job, Event::NeedsDecision(DecisionReason::CannotContinue));
                }
                Looked::Foreign => {}
                Looked::Unreadable => {
                    pass.note(&repo.name, Some(job.id), "cannot read its pull request");
                }
            }
        }
        Ok(merged)
    }

    /// Merged jobs: done once the default branch is green, and then cleaned up. Why one still holds the
    /// repository, when nothing else would say so.
    fn settle(&self, pass: &mut Pass, repo: &Repo) -> store::Result<Option<Pause>> {
        let mut held = None;
        for job in pass.jobs(&repo.name)? {
            if !job.merged || !matches!(job.state, State::Merged | State::NeedsDecision) {
                continue;
            }
            match &repo.main {
                Colour::Red(_) if job.state == State::Merged => {
                    pass.apply(&job, Event::DefaultRed);
                }
                Colour::Green => {
                    // Checks that only run on pull requests are judged on the merged one's last head.
                    let mut only = repo.required.clone();
                    only.retain(|c| !repo.on_default.contains(c));
                    if !only.is_empty() {
                        let Some(Looked::Ours(p)) = job
                            .pr
                            .map(|p| pass.pull(&repo.name, &repo.branch, p.number))
                        else {
                            pass.note(&repo.name, Some(job.id), "cannot read its pull request");
                            held = Some(Pause::Unreadable);
                            continue;
                        };
                        match colour(pass.gh.as_ref(), &repo.name, &p.head, &only) {
                            Colour::Green => {}
                            Colour::Red(_) => {
                                if job.state == State::Merged {
                                    pass.apply(&job, Event::MergedCheckRed);
                                    held = Some(Pause::NeedsDecision);
                                }
                                continue;
                            }
                            Colour::Pending | Colour::Unknown => {
                                held = Some(Pause::MergedNotGreen);
                                continue;
                            }
                        }
                    }
                    if let Some(done) = pass.apply(&job, Event::DefaultGreen) {
                        if let Err(why) = self.workspace.clean_up(&pass.enabled, &done, &pass.token)
                        {
                            pass.note(&repo.name, Some(done.id), why.0);
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(held)
    }

    /// A first failed attempt is queued again. A second one, or a failed further turn, is the owner's.
    fn retry(&self, pass: &mut Pass, repo: &Repo) -> store::Result<()> {
        for job in pass.jobs(&repo.name)? {
            if job.state != State::Failed {
                continue;
            }
            let event = if job.pr.is_some_and(|p| !p.closed) {
                Event::NeedsDecision(DecisionReason::CannotContinue)
            } else if job.attempts >= MAX_ATTEMPTS {
                Event::NeedsDecision(DecisionReason::RepeatedFailure)
            } else {
                Event::Requeue
            };
            pass.apply(&job, event);
        }
        Ok(())
    }

    /// Open pull requests: note how their checks stand, and start a further turn where one is called for.
    /// Says when one is left to the owner although its checks fail.
    fn watch(&self, pass: &mut Pass, repo: &Repo) -> store::Result<Option<Pause>> {
        let mut not_ours = None;
        for mut job in pass.jobs(&repo.name)? {
            if pass.stop.is_stopped() {
                break;
            }
            let watched = matches!(
                job.state,
                State::PrOpen | State::ChecksRunning | State::InReview
            );
            let Some(pr) = job.pr.filter(|p| watched && !p.closed) else {
                continue;
            };
            let Looked::Ours(pull) = pass.pull(&repo.name, &repo.branch, pr.number) else {
                continue;
            };
            if pull.merged || pull.closed {
                continue;
            }
            let found = colour(pass.gh.as_ref(), &repo.name, &pull.head, &repo.required);
            // Nothing is changed on a branch whose head is not the runner's latest push: an earlier one
            // means the owner took commits off, which a further push would put back.
            let ours = pass.store.marks(job.id, Mark::Pushed)?.last() == Some(&pull.head);
            match found {
                Colour::Unknown => {}
                Colour::Pending => {
                    if job.state == State::PrOpen {
                        pass.apply(&job, Event::ChecksStarted);
                    }
                }
                Colour::Green => {
                    if job.state != State::InReview {
                        let Some(next) = pass.apply(&job, Event::ReviewReady) else {
                            continue;
                        };
                        job = next;
                    }
                    if ours {
                        self.review(pass, repo, &job, pr.number)?;
                    }
                }
                Colour::Red(failed) => {
                    if job.state == State::PrOpen {
                        let Some(next) = pass.apply(&job, Event::ChecksStarted) else {
                            continue;
                        };
                        job = next;
                    }
                    if !ours {
                        pass.note(&repo.name, Some(job.id), Pause::NotOurCommit.reason());
                        not_ours = Some(Pause::NotOurCommit);
                        continue;
                    }
                    let tried = pass.store.marks(job.id, Mark::Checks)?;
                    if tried.contains(&pull.head) {
                        // The turn changed nothing.
                        pass.apply(&job, Event::NeedsDecision(DecisionReason::CannotContinue));
                    } else if !turn_left(pass, &job)? {
                        pass.apply(&job, Event::NeedsDecision(DecisionReason::LimitHit));
                    } else {
                        let (why, unread) = explain(pass.gh.as_ref(), &repo.name, &failed);
                        for name in unread {
                            let what =
                                format!("the log of the failed check {name} could not be read");
                            pass.note(&repo.name, Some(job.id), what);
                        }
                        let further = Further {
                            step: TurnStep::FixChecks,
                            why: &why,
                        };
                        self.fix(pass, repo, &job, further, &[(Mark::Checks, pull.head)])?;
                    }
                }
            }
        }
        Ok(not_ours)
    }

    /// What `reviewer` wrote on the pull request's lines and reviews since the last turn. `None` when it
    /// cannot be read.
    fn feedback(
        &self,
        pass: &mut Pass,
        repo: &Repo,
        job: &Job,
        number: u32,
        reviewer: &str,
    ) -> store::Result<Option<Feedback>> {
        // Reviews first, so a summary that asks for changes is not the one left for later.
        let mut found = Vec::new();
        let mut outstanding = false;
        for (mark, endpoint) in [(Mark::Review, "reviews"), (Mark::Line, "comments")] {
            let after: u64 = pass
                .store
                .marks(job.id, mark)?
                .iter()
                .filter_map(|v| v.parse().ok())
                .max()
                .unwrap_or(0);
            let mut new = BTreeMap::new();
            for page in 1..=MAX_PAGES {
                let url = format!(
                    "repos/{}/pulls/{number}/{endpoint}?per_page={PAGE}&page={page}",
                    repo.name
                );
                let Ok(Value::Array(entries)) = json(pass.gh.as_ref(), &url, "review comments")
                else {
                    return Ok(None);
                };
                for c in &entries {
                    let Some(id) = c["id"].as_u64() else {
                        outstanding = true;
                        continue;
                    };
                    if id <= after {
                        continue;
                    }
                    let theirs = c["user"]["login"]
                        .as_str()
                        .is_some_and(|l| l.eq_ignore_ascii_case(reviewer))
                        && c["user"]["type"] == "User"
                        && c["performed_via_github_app"].is_null();
                    if !theirs {
                        continue;
                    }
                    // A request for changes counts even with nothing to hand to an agent.
                    let state = c["state"].as_str();
                    outstanding |= mark == Mark::Review
                        && (state.is_none() || state == Some("CHANGES_REQUESTED"));
                    let asks = mark == Mark::Line
                        || matches!(state, Some("COMMENTED" | "CHANGES_REQUESTED"));
                    let body = c["body"].as_str().map(str::trim).unwrap_or_default();
                    if !asks || body.is_empty() {
                        continue;
                    }
                    let on = c["path"].as_str().map(|p| format!("On {p}: "));
                    new.insert(id, format!("{}{body}\n", on.unwrap_or_default()));
                }
                if entries.len() < PAGE {
                    break;
                }
                // Oldest first, so what was not read is the newest.
                outstanding |= page == MAX_PAGES;
            }
            found.extend(new.into_iter().map(|(id, piece)| (mark, id, piece)));
        }
        outstanding |= !found.is_empty();
        Ok(Some(Feedback {
            new: found,
            outstanding,
        }))
    }

    /// New comments of the account the owner named start a further turn.
    fn review(&self, pass: &mut Pass, repo: &Repo, job: &Job, number: u32) -> store::Result<()> {
        let Some(reviewer) = pass.enabled.reviewer(&repo.name).map(str::to_string) else {
            return Ok(());
        };
        let Some(Feedback { new: found, .. }) =
            self.feedback(pass, repo, job, number, &reviewer)?
        else {
            return Ok(());
        };
        if found.is_empty() {
            return Ok(());
        }
        if !turn_left(pass, job)? {
            pass.apply(job, Event::NeedsDecision(DecisionReason::LimitHit));
            return Ok(());
        }
        // A mark moves only past what the agent is given, so the rest is read for a later turn.
        let mut text = String::new();
        let mut marks: Vec<(Mark, String)> = Vec::new();
        for (mark, id, mut piece) in found {
            if text.len() + piece.len() > MAX_FEEDBACK {
                if !text.is_empty() {
                    break;
                }
                let mut end = MAX_FEEDBACK;
                while !piece.is_char_boundary(end) {
                    end -= 1;
                }
                piece.truncate(end);
                pass.note(&repo.name, Some(job.id), "a long review comment was cut");
            }
            text.push_str(&piece);
            marks.retain(|(m, _)| *m != mark);
            marks.push((mark, id.to_string()));
        }
        let why = format!("The reviewer's comments:\n{text}");
        let further = Further {
            step: TurnStep::FixReview,
            why: &why,
        };
        self.fix(pass, repo, job, further, &marks)
    }

    fn approved(
        &self,
        pass: &Pass,
        repo: &Repo,
        job: &Job,
    ) -> store::Result<Result<Approved, NotApproved>> {
        let file = pass.store.tracker_file(job.id)?;
        let read = |path: &str| {
            let path: Vec<String> = path.split('/').map(segment).collect();
            let url = format!(
                "repos/{}/contents/{}?ref={}",
                repo.name,
                path.join("/"),
                repo.branch
            );
            match pass.gh.raw(&url) {
                Reply::Ok(text) => Ok(text),
                Reply::NotFound => Err(NotApproved::Changed),
                Reply::Unreadable => Err(NotApproved::Unreadable),
            }
        };
        let (tracker, prompt) = match (read(&file), read(STARTER_LEAD_PATH)) {
            (Ok(t), Ok(p)) => (t, p),
            (Err(e), _) | (_, Err(e)) => return Ok(Err(e)),
        };
        let items = crate::approve::items(&file, &tracker);
        let mut found = Vec::new();
        for (n, item) in items.iter().enumerate() {
            let text = approved_text(item);
            if pass
                .store
                .approval_matches(job.id, &file, &text, prompt.as_bytes())?
            {
                found.push(n);
            }
        }
        let open = found
            .iter()
            .copied()
            .find(|n| items[*n].state != ItemState::Done);
        Ok(match open.or(found.first().copied()) {
            Some(at) => Ok(Approved {
                file,
                items,
                at,
                prompt,
            }),
            None => Err(NotApproved::Changed),
        })
    }

    /// Why the item cannot be started now although it is still as approved: claimed, blocked or waiting.
    fn held(
        &self,
        pass: &Pass,
        repo: &Repo,
        found: &Approved,
        pushed: &[String],
        left: &[String],
    ) -> Option<&'static str> {
        let item = &found.items[found.at];
        // The short text of a table row can lack its task, and so what it waits for or what another names it by.
        let mut cells = found.items.clone();
        for item in cells.iter_mut().filter(|i| i.kind == Kind::Table) {
            item.bare = Some(item.source.name.clone());
        }
        let waits = |items: &[Item]| {
            unfinished_dependency(items, item).is_some()
                || unfinished_dependency(items, &cells[found.at]).is_some()
        };
        if waits(&found.items) || waits(&cells) {
            return Some("it depends on an item that is not done");
        }
        let gh = pass.gh.as_ref();
        let mut branches = Vec::new();
        for page in 1..=MAX_PAGES {
            let url = format!("repos/{}/branches?per_page={PAGE}&page={page}", repo.name);
            let Ok(Value::Array(entries)) = json(gh, &url, "branches") else {
                return Some("cannot read the branches");
            };
            branches.extend(
                entries
                    .iter()
                    .filter_map(|b| b["name"].as_str().map(str::to_string)),
            );
            if entries.len() < PAGE {
                break;
            }
            if page == MAX_PAGES {
                return Some("too many branches to check for claims");
            }
        }
        let url = format!("repos/{}/pulls?state=open&per_page={PAGE}", repo.name);
        let Ok(Value::Array(pulls)) = json(gh, &url, "pull requests") else {
            return Some("cannot read the pull requests");
        };
        // What this job's own earlier attempts left is not another's claim, and nor is what earlier jobs did,
        // unless a pull request is open for it now, or may be on a further page.
        let heads = || pulls.iter().filter_map(|p| p["head"]["ref"].as_str());
        let own = |b: &str| {
            let mark = branch_mark(b);
            pushed.contains(&mark)
                || left.contains(&mark) && pulls.len() < PAGE && !heads().any(|h| h == b)
        };
        let project = Project {
            items: found.items.clone(),
            branches: branches
                .into_iter()
                .filter(|b| *b != repo.branch && !own(b))
                .map(|name| Branch {
                    name,
                    is_default: false,
                    current: false,
                    ahead: 0,
                    behind: 0,
                    last_commit_ts: 0,
                    last_subject: String::new(),
                    status: "active".into(),
                    pr: None,
                    worktree: None,
                })
                .collect(),
            prs: pulls
                .iter()
                .filter_map(|p| {
                    let branch = p["head"]["ref"].as_str()?.to_string();
                    (!own(&branch)).then(|| Pr {
                        number: u32::try_from(p["number"].as_u64().unwrap_or(0)).unwrap_or(0),
                        title: String::new(),
                        branch,
                        fork: false,
                        is_draft: false,
                        url: String::new(),
                        updated_at: String::new(),
                        author: String::new(),
                    })
                })
                .collect(),
            ..Default::default()
        };
        // A pull request from an agent's branch is a claim even when the row does not cite it.
        let by_name = |b: &str| branch_names_item(b, item);
        // The queue goes by the short text, so a branch for what a later cell says is looked for here.
        let by_cells = |b: &str| branch_names_item(b, &cells[found.at]);
        let claimed = project
            .prs
            .iter()
            .any(|p| by_name(&p.branch) || by_cells(&p.branch))
            || project.branches.iter().any(|b| by_cells(&b.name));
        // No person phrases: the owner approved this item.
        let on_hold = build_queue_with(&project, &[])
            .on_hold
            .iter()
            .any(|h| h.id == item.id);
        (claimed || on_hold).then_some("the item is claimed, blocked or waits on another")
    }

    /// One agent turn per repository, across processes. Parking a job frees the repository's run lock up
    /// to about a second before its turn notices and ends the agent, so that lock alone does not say the
    /// repository is idle. `None` while another turn holds it.
    fn turn_lock(&self, repository: &str) -> store::Result<Option<File>> {
        let folder = self.data_dir.join("runner-turns");
        std::fs::create_dir_all(&folder)?;
        // `+` is in no GitHub name.
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(folder.join(format!("{}.lock", repository.replace('/', "+"))))?;
        match file.try_lock() {
            Ok(()) => Ok(Some(file)),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(e)) => Err(e.into()),
        }
    }

    /// The check before every launch of an agent (phase C6).
    fn check(&self, pass: &mut Pass, repo: &str, job: i64) -> bool {
        let connect = self.connect;
        match preflight::check(&pass.enabled, repo, self.credentials, connect) {
            Ok(_) => true,
            Err(refusal) => {
                pass.note(repo, Some(job), refusal.to_string());
                false
            }
        }
    }

    /// Launches the first queued job that can start, unless the repository already has one under way.
    fn launch_next(&self, pass: &mut Pass, repo: &Repo) -> store::Result<Option<Pause>> {
        let jobs = pass.jobs(&repo.name)?;
        if jobs
            .iter()
            .any(|j| j.state.is_running() && j.state != State::Done)
        {
            return Ok(None);
        }
        // A stop during a further turn parks a job whose work is not merged yet: the next one waits for the
        // owner to merge or close it.
        if jobs
            .iter()
            .any(|j| j.state == State::Parked && !j.merged && j.pr.is_some_and(|p| !p.closed))
        {
            return Ok(Some(Pause::ParkedPullRequest));
        }
        // No job is under way here, so a branch that one left is no claim on what was approved, unless its pull
        // request is still open.
        let over = |j: &&Job| j.merged || j.pr.is_none_or(|p| p.closed);
        let mut left = Vec::new();
        for job in jobs.iter().filter(over) {
            left.extend(pass.store.marks(job.id, Mark::Branch)?);
        }
        for job in jobs.into_iter().filter(|j| j.state == State::Queued) {
            if pass.stop.is_stopped() {
                break;
            }
            let cannot = Event::NeedsDecision(DecisionReason::CannotContinue);
            // A new attempt could not record a second pull request beside an open one.
            if job.pr.is_some_and(|p| !p.closed) {
                pass.apply(&job, cannot);
                return Ok(Some(Pause::NeedsDecision));
            }
            let found = match self.approved(pass, repo, &job)? {
                Ok(found) if found.items[found.at].state != ItemState::Done => found,
                Ok(_) | Err(NotApproved::Changed) => {
                    pass.note(
                        &repo.name,
                        Some(job.id),
                        "the item or the prompt is not as approved, or the item is done",
                    );
                    pass.apply(&job, cannot);
                    return Ok(Some(Pause::NeedsDecision));
                }
                Err(NotApproved::Unreadable) => return Ok(Some(Pause::Unreadable)),
            };
            let pushed = pass.store.marks(job.id, Mark::Branch)?;
            if let Some(why) = self.held(pass, repo, &found, &pushed, &left) {
                pass.note(&repo.name, Some(job.id), why);
                continue;
            }
            if !self.check(pass, &repo.name, job.id) {
                return Ok(Some(Pause::CheckRefused));
            }
            // Held until the turn and what follows it are over.
            let Some(_turn) = self.turn_lock(&repo.name)? else {
                pass.note(&repo.name, Some(job.id), EARLIER_TURN);
                return Ok(None);
            };
            let item = &found.items[found.at];
            let text = approved_text(item);
            let launched = pass.store.launch(
                job.id,
                &found.file,
                &text,
                found.prompt.as_bytes(),
                pass.now,
            );
            let job = match launched {
                Ok(job) => job,
                Err(e) => {
                    pass.note(&repo.name, Some(job.id), e.to_string());
                    return Ok(None);
                }
            };
            pass.note(&repo.name, Some(job.id), "launched");
            let worktree =
                match self
                    .workspace
                    .create(&pass.enabled, &job, branch_text(item), &pass.token)
                {
                    Ok(w) => w,
                    Err(why) => {
                        pass.note(&repo.name, Some(job.id), why.0);
                        pass.apply(&job, Event::Fail(FailReason::SetupError));
                        return Ok(None);
                    }
                };
            if let Some(job) = pass.apply(&job, Event::AgentStarted) {
                self.turn(pass, repo, &job, &worktree, &found, None)?;
            }
            return pause_of(pass, repo);
        }
        Ok(None)
    }

    /// A further turn, on the same terms as a launch.
    fn fix(
        &self,
        pass: &mut Pass,
        repo: &Repo,
        job: &Job,
        further: Further,
        marks: &[(Mark, String)],
    ) -> store::Result<()> {
        let found = match self.approved(pass, repo, job)? {
            Ok(found) => found,
            Err(NotApproved::Unreadable) => return Ok(()),
            Err(NotApproved::Changed) => {
                pass.apply(job, Event::NeedsDecision(DecisionReason::CannotContinue));
                return Ok(());
            }
        };
        if !self.check(pass, &repo.name, job.id) {
            return Ok(());
        }
        let Some(_turn) = self.turn_lock(&repo.name)? else {
            pass.note(&repo.name, Some(job.id), EARLIER_TURN);
            return Ok(());
        };
        // The job will no longer wait for its merge: GitHub must not merge what is being changed. Where that
        // cannot be made sure, no turn starts; the next pass tries again.
        if let Some(pr) = job.pr.filter(|p| !p.closed) {
            if !self.withdraw(pass, &repo.name, job, pr.number)? {
                pass.note(
                    &repo.name,
                    Some(job.id),
                    "auto-merge may still be on, so no further turn starts",
                );
                return Ok(());
            }
        }
        let item = &found.items[found.at];
        let text = approved_text(item);
        let started = pass.store.request_fix(
            job.id,
            &found.file,
            &text,
            found.prompt.as_bytes(),
            pass.now,
        );
        let job = match started {
            Ok(job) => job,
            Err(e) => {
                pass.note(&repo.name, Some(job.id), e.to_string());
                return Ok(());
            }
        };
        // Written before the turn, so a restart does not start the same one again.
        for (mark, value) in marks {
            pass.store.mark(job.id, *mark, value, pass.now)?;
        }
        match self
            .workspace
            .resume(&pass.enabled, &job, branch_text(item), &pass.token)
        {
            Ok(worktree) => self.turn(pass, repo, &job, &worktree, &found, Some(further)),
            Err(refused) => {
                pass.note(&repo.name, Some(job.id), refused.0);
                pass.apply(&job, Event::Fail(FailReason::SetupError));
                Ok(())
            }
        }
    }

    /// One agent turn and what follows from it. An error on the way never leaves the job looking busy.
    fn turn(
        &self,
        pass: &mut Pass,
        repo: &Repo,
        job: &Job,
        worktree: &JobWorktree,
        found: &Approved,
        further: Option<Further>,
    ) -> store::Result<()> {
        let done = self.supervised(pass, repo, job, worktree, found, further);
        if done.is_err() {
            let _ = pass
                .store
                .apply(job.id, Event::Fail(FailReason::RunnerStopped), pass.now);
        }
        done
    }

    fn supervised(
        &self,
        pass: &mut Pass,
        repo: &Repo,
        job: &Job,
        worktree: &JobWorktree,
        found: &Approved,
        further: Option<Further>,
    ) -> store::Result<()> {
        let scratch = self
            .data_dir
            .join("runner-scratch")
            .join(format!("j{}", job.id));
        std::fs::create_dir_all(&scratch)?;
        // There before the turn, so that a sandbox which can only hide what exists hides it too.
        runner_link::prepare_control_dir(&self.data_dir)?;
        let spec = JobSpec {
            worktree: worktree.path.clone(),
            scratch,
            item_id: job.item_id.clone(),
            item_text: approved_text(&found.items[found.at]),
            tracker_file: found.file.clone(),
            lead_prompt: found.prompt.clone(),
            step: further.map_or(TurnStep::Build, |f| f.step),
            feedback: further.map(|f| f.why.to_string()),
            model: self.config.model.clone(),
            // No shell, so no command: one runs `ls` or `cat` with no allow rule, which is more than
            // `AGENTS.md` lets the agent run. The runner commits what the agent leaves.
            shell: false,
            allow_commands: Vec::new(),
            deny_read: deny_read(&self.data_dir, job),
            commit_name: self.config.identity.name.clone(),
            commit_email: self.config.identity.email.clone(),
            timeouts: self.config.timeouts,
            max_usd: self.config.max_usd,
            accept_not_contained: self.config.accept_not_contained,
        };
        let recorded = Recorded {
            adapter: self.adapter,
            data_dir: &self.data_dir,
            job,
        };
        let (base, started) = (pass.now, Instant::now());
        let clock =
            move || base.saturating_add(i64::try_from(started.elapsed().as_secs()).unwrap_or(0));
        let end = supervise::run_turn(
            pass.store,
            job.id,
            &recorded,
            spec,
            pass.stop,
            &mut |_| {},
            &clock,
        );
        pass.now = clock();
        let event = match end {
            Ok(TurnEnd::Finished(r)) => match r.outcome {
                Outcome::Succeeded => return self.publish(pass, repo, job, worktree),
                Outcome::Stopped => Event::Park,
                _ => Event::Fail(FailReason::AgentError),
            },
            // The job is already moved on.
            Ok(TurnEnd::LimitHit(..)) => {
                pass.note(&repo.name, Some(job.id), "a job limit was reached");
                return Ok(());
            }
            Ok(TurnEnd::Stopped(_)) => {
                pass.note(&repo.name, Some(job.id), "stopped, so the job is parked");
                return Ok(());
            }
            Ok(TurnEnd::Superseded(_)) => {
                pass.note(&repo.name, Some(job.id), "the job was moved on elsewhere");
                return Ok(());
            }
            Err(supervise::Error::Store(e)) => return Err(e),
            Err(e) => {
                pass.note(&repo.name, Some(job.id), e.to_string());
                match e {
                    // Trying again would be refused again.
                    supervise::Error::CannotEnforce(_)
                    | supervise::Error::Adapter(AgentFailed::NotContained(_)) => {
                        Event::NeedsDecision(DecisionReason::CannotContinue)
                    }
                    _ => Event::Fail(FailReason::SetupError),
                }
            }
        };
        pass.apply(job, event);
        Ok(())
    }

    /// Asked before each step that writes outside the runner. A stop or a runner turned off parks the job;
    /// a job that another process moved on is left alone. The answer doubles as a heartbeat.
    fn may_write(&self, pass: &mut Pass, repo: &Repo, job: &Job) -> store::Result<bool> {
        if pass.stop.is_stopped() || supervise::halted(&self.data_dir, &repo.name) {
            pass.apply(job, Event::Park);
            return Ok(false);
        }
        match pass.store.heartbeat(job.id, pass.now) {
            Ok(()) => Ok(true),
            Err(store::Error::NotHolder) => {
                pass.note(
                    &repo.name,
                    Some(job.id),
                    "the job was moved on elsewhere, so nothing more is written",
                );
                Ok(false)
            }
            Err(e) => Err(e),
        }
    }

    /// Pushes the branch and, for a first turn, opens the pull request. Both are audited first.
    fn publish(
        &self,
        pass: &mut Pass,
        repo: &Repo,
        job: &Job,
        worktree: &JobWorktree,
    ) -> store::Result<()> {
        let failed = Event::Fail(FailReason::AgentError);
        // The turn may have taken hours: the owner may have stopped or turned the runner off since.
        if !self.may_write(pass, repo, job)? {
            return Ok(());
        }
        // A further turn: the pull request must still be as the runner left it, or the push could put
        // back what the owner removed, or remake a branch that is done with.
        if let Some(pr) = job.pr.filter(|p| !p.closed) {
            let last = pass.store.marks(job.id, Mark::Pushed)?.pop();
            match pass.pull(&repo.name, &repo.branch, pr.number) {
                Looked::Ours(p) if !p.merged && !p.closed && Some(&p.head) == last.as_ref() => {
                    // Nothing new is pushed onto a pull request that would merge itself: the runner's
                    // request is withdrawn first, to be judged again on the new commit.
                    if p.auto_merge {
                        let asked = !merge_marks(pass.store, job.id, Mark::AutoMerge, pr.number)?
                            .is_empty();
                        let off = match p.id.filter(|_| asked) {
                            Some(id) => self.switch_off(pass, &repo.name, job, pr.number, &id)?,
                            None => false,
                        };
                        if !off {
                            pass.note(
                                &repo.name,
                                Some(job.id),
                                "auto-merge is on for its pull request, so nothing was pushed",
                            );
                            pass.apply(job, Event::NeedsDecision(DecisionReason::CannotContinue));
                            return Ok(());
                        }
                    }
                }
                Looked::Unreadable => {
                    pass.note(&repo.name, Some(job.id), "cannot read its pull request");
                    pass.apply(job, failed);
                    return Ok(());
                }
                _ => {
                    pass.note(
                        &repo.name,
                        Some(job.id),
                        "its pull request changed during the turn, so nothing was pushed",
                    );
                    pass.apply(job, Event::NeedsDecision(DecisionReason::CannotContinue));
                    return Ok(());
                }
            }
        }
        // A pull request the runner opened and never recorded: what is on there must not merge the push.
        if job.pr.is_none_or(|p| p.closed) {
            let Some(open) = open_for(pass, repo, &worktree.branch) else {
                pass.note(&repo.name, Some(job.id), "cannot read the pull requests");
                pass.apply(job, failed);
                return Ok(());
            };
            if open.iter().any(|p| !p["auto_merge"].is_null()) {
                pass.note(
                    &repo.name,
                    Some(job.id),
                    "auto-merge is on for its pull request, so nothing was pushed",
                );
                pass.apply(job, Event::NeedsDecision(DecisionReason::CannotContinue));
                return Ok(());
            }
        }
        // Reading the pull request takes time too.
        if !self.may_write(pass, repo, job)? {
            return Ok(());
        }
        pass.store.audit_write(job.id, "push branch", pass.now)?;
        let pushed = self.workspace.publish(
            &pass.enabled,
            job,
            worktree,
            &self.config.identity,
            &pass.token,
        );
        let head = match pushed {
            Ok(head) => head,
            Err(why) => {
                pass.note(&repo.name, Some(job.id), why.0);
                // A stop that arrived during the commit or the push is not a failed attempt.
                if self.may_write(pass, repo, job)? {
                    pass.apply(job, failed);
                }
                return Ok(());
            }
        };
        pass.store.mark(job.id, Mark::Pushed, &head, pass.now)?;
        let branch = branch_mark(&worktree.branch);
        pass.store.mark(job.id, Mark::Branch, &branch, pass.now)?;
        let mut number = job.pr.filter(|p| !p.closed).map(|p| p.number);
        if number.is_none() {
            number = open_for(pass, repo, &worktree.branch)
                .and_then(|open| open.first()?["number"].as_u64())
                .and_then(|n| u32::try_from(n).ok());
        }
        let number = match number {
            Some(n) => n,
            None => {
                if !self.may_write(pass, repo, job)? {
                    return Ok(());
                }
                pass.store
                    .audit_write(job.id, "open pull request", pass.now)?;
                let merging = match pass.enabled.auto_merge(&repo.name) {
                    None => "The runner does not merge: review and merge it yourself.",
                    Some(_) => {
                        "The runner does not merge. It may turn on GitHub's auto-merge for this pull \
                         request, so that GitHub merges it once the required reviews and checks pass."
                    }
                };
                let request = NewPullRequest {
                    repository: repo.name.clone(),
                    head: worktree.branch.clone(),
                    base: repo.branch.clone(),
                    title: format!("Queue job {} ({})", job.id, worktree.branch),
                    body: format!(
                        "Opened by the Oratio Vibe runner for queue job {}. An unattended agent wrote \
                         this change and nobody has reviewed it. {merging}",
                        job.id
                    ),
                };
                match self
                    .workspace
                    .open_pull_request(&pass.enabled, &request, &pass.token)
                {
                    Ok(n) => n,
                    Err(why) => {
                        pass.note(&repo.name, Some(job.id), why.0);
                        pass.apply(job, failed);
                        return Ok(());
                    }
                }
            }
        };
        pass.apply(job, Event::PrOpened { number });
        Ok(())
    }
}

/// The open pull requests from a branch of the repository itself. `None` when they cannot be read.
fn open_for(pass: &Pass, repo: &Repo, branch: &str) -> Option<Vec<Value>> {
    let owner = repo.name.split('/').next().unwrap_or_default();
    let url = format!("repos/{}/pulls?state=open&head={owner}:{branch}", repo.name);
    match json(pass.gh.as_ref(), &url, "pull requests").ok()? {
        Value::Array(open) => Some(open),
        _ => None,
    }
}

/// Whether anything stops a launch or a further turn in the repository.
fn pause_of(pass: &Pass, repo: &Repo) -> store::Result<Option<Pause>> {
    if pass
        .jobs(&repo.name)?
        .iter()
        .any(|j| j.state == State::NeedsDecision)
    {
        return Ok(Some(Pause::NeedsDecision));
    }
    if !pass.allowlisted {
        return Ok(Some(Pause::NoAllowlist));
    }
    // Nothing would ever turn the default branch green.
    if repo.on_default.is_empty() && !repo.required.is_empty() {
        return Ok(Some(Pause::NoDefaultCheck));
    }
    Ok(match repo.main {
        Colour::Green => None,
        Colour::Red(_) => Some(Pause::DefaultRed),
        Colour::Pending => Some(Pause::DefaultNotGreen),
        Colour::Unknown => Some(Pause::Unreadable),
    })
}

#[cfg(test)]
#[path = "merge_loop_tests.rs"]
mod tests;
