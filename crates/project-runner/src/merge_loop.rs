//! The merge loop (`docs/specs/lead-runner.md`, sections 4.3 and 5, phase C4): follow each job's pull request,
//! start a further agent turn for a failing required check or the owner's review comment, and start the next
//! queued job once the previous one is merged and the default branch is green. Launching pauses while the
//! default branch is not green, a job in the repository needs a decision, or the repository check refuses.
//!
//! **The runner never merges.** Its writes outside its own database and folders are two: the push of a job's
//! `queue/` branch ([`crate::worktree`]) and the opening of its pull request ([`crate::publish`]).
//!
//! **Nothing calls this yet.** The `project-runner` binary has no command that runs it: no real job may be
//! launched before the limits of phase C5 are in (spec section 7).
//!
//! GitHub is read again on every pass that does anything; the event feed only says when to look. Text from
//! GitHub (check names, review comments) goes to the agent as delimited data and is never stored.

use crate::adapter::{
    Adapter, AgentEvent, Error as AgentFailed, JobSpec, Outcome, StopFlag, Timeouts,
};
use crate::credentials::{CredentialStore, Token};
use crate::github::{GitHub, Reply};
use crate::preflight::{self, json, plain_branch, segment, Required, MAX_PAGES, PAGE};
use crate::publish::{self, NewPullRequest};
use crate::settings::{self, Enabled};
use crate::state::{DecisionReason, Event, FailReason, State, MAX_ATTEMPTS};
use crate::store::{self, database_file, Job, Mark, StaleRun, Store};
use crate::worktree::{self, Identity, JobWorktree, Origin, Refused};
use project_core::events::{self, FeedState, PollStatus};
use project_core::model::{Branch, Item, Pr, Project, State as ItemState};
use project_core::parse;
use project_core::queue::{branch_names_item, build_queue_with, unfinished_dependency};
use project_core::starter::STARTER_LEAD_PATH;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// With nothing new in the feed, GitHub is still read this often: review comments are not in the feed.
const RECONCILE_SECS: i64 = 300;
/// An agent turn whose runner was silent this long, and is gone, has failed.
const STALE_SECS: i64 = 300;
const HEARTBEAT_SECS: u64 = 30;
/// The most further turns one job gets, whatever asks for them.
const MAX_FIX_TURNS: usize = 4;
const MAX_FEEDBACK: usize = 6000;
/// A required check that reached one of these has failed. `cancelled` and `skipped` are "not yet".
const FAILED: &[&str] = &["failure", "timed_out", "action_required", "startup_failure"];

/// What the owner chose for the agents the loop starts.
#[derive(Debug, Clone)]
pub struct Config {
    pub identity: Identity,
    pub model: Option<String>,
    pub allow_commands: Vec<String>,
    pub timeouts: Timeouts,
    pub max_usd: Option<f64>,
    /// The owner acknowledged that jobs are not contained.
    pub accept_not_contained: bool,
}

/// What the loop does to repositories: [`Local`] outside tests.
pub trait Workspace {
    fn create(&self, enabled: &Enabled, job: &Job, item_text: &str)
        -> Result<JobWorktree, Refused>;
    fn resume(&self, enabled: &Enabled, job: &Job, item_text: &str)
        -> Result<JobWorktree, Refused>;
    /// Commits what is left and pushes the job's branch; the pushed commit.
    fn publish(
        &self,
        enabled: &Enabled,
        job: &Job,
        worktree: &JobWorktree,
        identity: &Identity,
        token: &Token,
    ) -> Result<String, Refused>;
    fn open_pull_request(&self, pr: &NewPullRequest, token: &Token) -> Result<u32, Refused>;
    fn clean_up(&self, enabled: &Enabled, job: &Job) -> Result<(), Refused>;
    /// Whether no program is running in any of the job's worktrees.
    fn quiet(&self, job: &Job) -> bool;
}

/// The runner's clones in the app's data folder, and GitHub.
pub struct Local {
    pub data_dir: PathBuf,
}

impl Workspace for Local {
    fn create(&self, enabled: &Enabled, job: &Job, item: &str) -> Result<JobWorktree, Refused> {
        worktree::create(enabled, &self.data_dir, job, item)
    }
    fn resume(&self, enabled: &Enabled, job: &Job, item: &str) -> Result<JobWorktree, Refused> {
        let origin = Origin::github(&job.repository);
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
        let origin = Origin::github(&job.repository);
        worktree::publish_from(enabled, &self.data_dir, job, wt, identity, token, &origin)
    }
    fn open_pull_request(&self, pr: &NewPullRequest, token: &Token) -> Result<u32, Refused> {
        publish::open(pr, token)
    }
    fn clean_up(&self, enabled: &Enabled, job: &Job) -> Result<(), Refused> {
        worktree::clean_up(enabled, &self.data_dir, job).map(|_| ())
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

/// Why nothing is launched in a repository. The text is stored and shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pause {
    DefaultRed,
    DefaultNotGreen,
    NeedsDecision,
    CheckRefused,
    Unreadable,
}

impl Pause {
    pub fn reason(self) -> &'static str {
        match self {
            Pause::DefaultRed => "the default branch is red",
            Pause::DefaultNotGreen => "the default branch is not green yet",
            Pause::NeedsDecision => "a job needs a decision",
            Pause::CheckRefused => "the repository check refused",
            Pause::Unreadable => "GitHub cannot be read",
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
    Red(Vec<String>),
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
            failed.push(context.clone());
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

/// The database and settings, one by one: never the data folder, which also holds the job's own clone.
pub fn deny_read(data_dir: &Path) -> Vec<PathBuf> {
    let database = database_file(data_dir);
    let mut all = vec![settings::settings_file(data_dir), database.clone()];
    for suffix in ["-journal", "-wal", "-shm"] {
        let mut name = database.clone().into_os_string();
        name.push(suffix);
        all.push(name.into());
    }
    all
}

pub type Connect<'a> = dyn Fn(Token) -> Option<Box<dyn GitHub>> + 'a;

pub struct Runner<'a> {
    pub data_dir: PathBuf,
    pub config: Config,
    pub adapter: &'a dyn Adapter,
    pub credentials: &'a dyn CredentialStore,
    pub connect: &'a Connect<'a>,
    pub workspace: &'a dyn Workspace,
    pub feed: &'a mut dyn Feed,
    /// When each repository was last read in full.
    pub seen: BTreeMap<String, i64>,
}

/// One pass over everything.
struct Pass<'p> {
    store: &'p mut Store,
    enabled: Enabled,
    gh: Box<dyn GitHub>,
    token: Token,
    now: i64,
    stop: &'p StopFlag,
    notes: Vec<Note>,
}

impl Pass<'_> {
    fn note(&mut self, repo: &str, job: Option<i64>, what: impl Into<String>) {
        self.notes.push(Note {
            repository: repo.to_string(),
            job,
            what: what.into(),
        });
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
            return Ok(vec![Note {
                repository: String::new(),
                job: None,
                what: "no token or no gh program, so nothing is read".into(),
            }]);
        };
        let mut pass = Pass {
            store,
            enabled,
            gh,
            token,
            now,
            stop,
            notes: Vec::new(),
        };
        let mut due = Vec::new();
        for name in &repositories {
            match self.feed.poll(name, now) {
                Signal::RateLimited => {
                    pass.note(name, None, "GitHub asked to wait");
                    return Ok(pass.notes);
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
        self.recover(&mut pass, &repositories)?;
        for name in due {
            if pass.stop.is_stopped() {
                break;
            }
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
                let found = pulls.iter().find_map(|p| {
                    let number = u32::try_from(p["number"].as_u64()?).ok()?;
                    let ours = same_repository(&p["head"]["repo"]["full_name"], name)
                        && p["base"]["ref"] == branch.as_str()
                        && p["head"]["ref"]
                            .as_str()
                            .and_then(|r| r.strip_prefix("queue/"))
                            .is_some_and(|slug| worktree::is_of_job(slug, job.id))
                        && job.pr.is_none_or(|old| number > old.number);
                    ours.then_some(number)
                });
                let Some(number) = found else {
                    continue;
                };
                let workspace = self.workspace;
                let gone = |run: &StaleRun| !alive(run.pid) && workspace.quiet(&job);
                match pass.store.recover_pr(job.id, number, pass.now, gone) {
                    Ok(_) => pass.note(name, Some(job.id), "found its pull request"),
                    Err(e) => pass.note(name, Some(job.id), e.to_string()),
                }
            }
        }
        let jobs = pass.store.jobs()?;
        let workspace = self.workspace;
        let gone = |run: &StaleRun| {
            !alive(run.pid)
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
        let Some(repo) = pass.repository(name) else {
            pass.note(name, None, Pause::Unreadable.reason());
            return pass
                .store
                .set_pause(name, Some(Pause::Unreadable.reason()), pass.now);
        };
        self.follow(pass, &repo)?;
        self.settle(pass, &repo)?;
        self.retry(pass, &repo)?;
        let mut pause = pause_of(pass, &repo)?;
        if pause.is_none() {
            self.watch(pass, &repo)?;
            pause = pause_of(pass, &repo)?;
        }
        if pause.is_none() {
            pause = self.launch_next(pass, &repo)?;
        }
        pass.store
            .set_pause(name, pause.map(Pause::reason), pass.now)
    }

    /// Merges and closes, for every recorded pull request that is not done with.
    fn follow(&self, pass: &mut Pass, repo: &Repo) -> store::Result<()> {
        for job in pass.jobs(&repo.name)? {
            let Some(pr) = job.pr else {
                continue;
            };
            if job.merged || job.state == State::Done {
                continue;
            }
            match pass.pull(&repo.name, &repo.branch, pr.number) {
                Looked::Ours(p) if p.merged => {
                    pass.apply(&job, Event::Merged);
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
        Ok(())
    }

    /// Merged jobs: done once the default branch is green, and then cleaned up.
    fn settle(&self, pass: &mut Pass, repo: &Repo) -> store::Result<()> {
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
                            continue;
                        };
                        if colour(pass.gh.as_ref(), &repo.name, &p.head, &only) != Colour::Green {
                            continue;
                        }
                    }
                    if let Some(done) = pass.apply(&job, Event::DefaultGreen) {
                        if let Err(why) = self.workspace.clean_up(&pass.enabled, &done) {
                            pass.note(&repo.name, Some(done.id), why.0);
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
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
    fn watch(&self, pass: &mut Pass, repo: &Repo) -> store::Result<()> {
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
            // Nothing is changed on a branch whose head the runner did not push.
            let ours = pass.store.marks(job.id, Mark::Pushed)?.contains(&pull.head);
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
                        pass.note(
                            &repo.name,
                            Some(job.id),
                            "checks fail on a commit the runner did not push",
                        );
                        continue;
                    }
                    let tried = pass.store.marks(job.id, Mark::Checks)?;
                    if tried.contains(&pull.head) {
                        // The turn changed nothing.
                        pass.apply(&job, Event::NeedsDecision(DecisionReason::CannotContinue));
                    } else if !tried.is_empty() {
                        pass.apply(&job, Event::NeedsDecision(DecisionReason::RepeatedFailure));
                    } else {
                        let why = format!(
                            "These required checks fail on the pull request:\n{}",
                            failed.join("\n")
                        );
                        self.fix(pass, repo, &job, &why, &[(Mark::Checks, pull.head)])?;
                    }
                }
            }
        }
        Ok(())
    }

    /// New comments of the account the owner named, on the pull request's lines and reviews.
    fn review(&self, pass: &mut Pass, repo: &Repo, job: &Job, number: u32) -> store::Result<()> {
        let Some(reviewer) = pass.enabled.reviewer(&repo.name).map(str::to_string) else {
            return Ok(());
        };
        let mut text = String::new();
        let mut marks = Vec::new();
        for (mark, endpoint) in [(Mark::Line, "comments"), (Mark::Review, "reviews")] {
            let after: u64 = pass
                .store
                .marks(job.id, mark)?
                .iter()
                .filter_map(|v| v.parse().ok())
                .max()
                .unwrap_or(0);
            let mut newest = after;
            for page in 1..=MAX_PAGES {
                let url = format!(
                    "repos/{}/pulls/{number}/{endpoint}?per_page={PAGE}&page={page}",
                    repo.name
                );
                let Ok(Value::Array(entries)) = json(pass.gh.as_ref(), &url, "review comments")
                else {
                    return Ok(());
                };
                for c in &entries {
                    let Some(id) = c["id"].as_u64().filter(|id| *id > after) else {
                        continue;
                    };
                    let theirs = c["user"]["login"]
                        .as_str()
                        .is_some_and(|l| l.eq_ignore_ascii_case(&reviewer))
                        && c["user"]["type"] == "User"
                        && c["performed_via_github_app"].is_null();
                    let asks = mark == Mark::Line
                        || matches!(c["state"].as_str(), Some("COMMENTED" | "CHANGES_REQUESTED"));
                    let body = c["body"].as_str().map(str::trim).unwrap_or_default();
                    if !theirs || !asks || body.is_empty() {
                        continue;
                    }
                    newest = newest.max(id);
                    if let Some(path) = c["path"].as_str() {
                        text.push_str(&format!("On {path}: "));
                    }
                    text.push_str(body);
                    text.push('\n');
                }
                if entries.len() < PAGE {
                    break;
                }
            }
            if newest > after {
                marks.push((mark, newest.to_string()));
            }
        }
        if marks.is_empty() {
            return Ok(());
        }
        let turns = pass
            .store
            .events(job.id)?
            .iter()
            .filter(|e| e.event == "fix requested")
            .count();
        if turns >= MAX_FIX_TURNS {
            pass.apply(job, Event::NeedsDecision(DecisionReason::LimitHit));
            return Ok(());
        }
        let mut end = text.len().min(MAX_FEEDBACK);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        let why = format!("The reviewer's comments:\n{text}");
        self.fix(pass, repo, job, &why, &marks)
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
        let role = parse::role_for(&file).unwrap_or_else(|| {
            parse::role_for_kind(&file, project_core::manifest::TrackerKind::Roadmap)
        });
        let mut items = parse::parse_markdown(&file, &tracker, &role);
        for (n, item) in items.iter_mut().enumerate() {
            item.id = format!("i{n}");
        }
        let mut found = Vec::new();
        for (n, item) in items.iter().enumerate() {
            if pass
                .store
                .approval_matches(job.id, &file, &item.text, prompt.as_bytes())?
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
    fn held(&self, pass: &Pass, repo: &Repo, job: &Job, found: &Approved) -> Option<&'static str> {
        let item = &found.items[found.at];
        if unfinished_dependency(&found.items, item).is_some() {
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
        // What this job's own earlier attempts left is not another's claim.
        let own = |b: &str| {
            b.strip_prefix("queue/")
                .is_some_and(|slug| worktree::is_of_job(slug, job.id))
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
        let claimed = project
            .prs
            .iter()
            .any(|p| branch_names_item(&p.branch, item));
        // No person phrases: the owner approved this item.
        let on_hold = build_queue_with(&project, &[])
            .on_hold
            .iter()
            .any(|h| h.id == item.id);
        (claimed || on_hold).then_some("the item is claimed, blocked or waits on another")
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
            if let Some(why) = self.held(pass, repo, &job, &found) {
                pass.note(&repo.name, Some(job.id), why);
                continue;
            }
            if !self.check(pass, &repo.name, job.id) {
                return Ok(Some(Pause::CheckRefused));
            }
            let text = found.items[found.at].text.clone();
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
            let worktree = match self.workspace.create(&pass.enabled, &job, &text) {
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
        why: &str,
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
        let text = found.items[found.at].text.clone();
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
        match self.workspace.resume(&pass.enabled, &job, &text) {
            Ok(worktree) => self.turn(pass, repo, &job, &worktree, &found, Some(why)),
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
        feedback: Option<&str>,
    ) -> store::Result<()> {
        let done = self.run_turn(pass, repo, job, worktree, found, feedback);
        if done.is_err() {
            let _ = pass
                .store
                .apply(job.id, Event::Fail(FailReason::RunnerStopped), pass.now);
        }
        done
    }

    fn run_turn(
        &self,
        pass: &mut Pass,
        repo: &Repo,
        job: &Job,
        worktree: &JobWorktree,
        found: &Approved,
        feedback: Option<&str>,
    ) -> store::Result<()> {
        let scratch = self
            .data_dir
            .join("runner-scratch")
            .join(format!("j{}", job.id));
        std::fs::create_dir_all(&scratch)?;
        let spec = JobSpec {
            worktree: worktree.path.clone(),
            scratch,
            item_id: job.item_id.clone(),
            item_text: found.items[found.at].text.clone(),
            tracker_file: found.file.clone(),
            lead_prompt: found.prompt.clone(),
            feedback: feedback.map(str::to_string),
            model: self.config.model.clone(),
            allow_commands: self.config.allow_commands.clone(),
            deny_read: deny_read(&self.data_dir),
            commit_name: self.config.identity.name.clone(),
            commit_email: self.config.identity.email.clone(),
            timeouts: self.config.timeouts,
            max_usd: self.config.max_usd,
            accept_not_contained: self.config.accept_not_contained,
        };
        let store = &mut *pass.store;
        let (now, started) = (pass.now, Instant::now());
        let mut beat = 0;
        let mut sink = |_: &AgentEvent| {
            let elapsed = started.elapsed().as_secs();
            if elapsed >= beat + HEARTBEAT_SECS {
                beat = elapsed;
                // After `recover_pr` this can answer `NotHolder`, which does not mean the run was
                // replaced. What the turn reports is checked when it is applied.
                let _ = store.heartbeat(job.id, now + elapsed as i64);
            }
        };
        let report = self.adapter.run(&spec, pass.stop, &mut sink);
        pass.now += i64::try_from(started.elapsed().as_secs()).unwrap_or(0);
        let event = match report {
            Ok(r) => match r.outcome {
                Outcome::Succeeded => return self.publish(pass, repo, job, worktree),
                Outcome::LimitHit => Event::NeedsDecision(DecisionReason::LimitHit),
                Outcome::Stopped => Event::Park,
                _ => Event::Fail(FailReason::AgentError),
            },
            Err(e) => {
                pass.note(&repo.name, Some(job.id), e.to_string());
                match e {
                    // Trying again would be refused again.
                    AgentFailed::NotContained(_) => {
                        Event::NeedsDecision(DecisionReason::CannotContinue)
                    }
                    _ => Event::Fail(FailReason::SetupError),
                }
            }
        };
        pass.apply(job, event);
        Ok(())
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
        let on = settings::load(&self.data_dir).is_ok_and(|e| e.allows(&repo.name));
        if !on || pass.stop.is_stopped() {
            pass.apply(job, Event::Park);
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
                pass.apply(job, failed);
                return Ok(());
            }
        };
        pass.store.mark(job.id, Mark::Pushed, &head, pass.now)?;
        let mut number = job.pr.filter(|p| !p.closed).map(|p| p.number);
        if number.is_none() {
            let owner = repo.name.split('/').next().unwrap_or_default();
            let url = format!(
                "repos/{}/pulls?state=open&head={owner}:{}",
                repo.name, worktree.branch
            );
            let existing = json(pass.gh.as_ref(), &url, "pull requests").ok();
            number = existing
                .as_ref()
                .and_then(|v| v[0]["number"].as_u64())
                .and_then(|n| u32::try_from(n).ok());
        }
        let number = match number {
            Some(n) => n,
            None => {
                pass.store
                    .audit_write(job.id, "open pull request", pass.now)?;
                let request = NewPullRequest {
                    repository: repo.name.clone(),
                    head: worktree.branch.clone(),
                    base: repo.branch.clone(),
                    title: format!("Queue job {} ({})", job.id, worktree.branch),
                    body: format!(
                        "Opened by the Project Explorer runner for queue job {}. An unattended agent wrote \
                         this change and nobody has reviewed it. The runner does not merge: review and merge \
                         it yourself.",
                        job.id
                    ),
                };
                match self.workspace.open_pull_request(&request, &pass.token) {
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

/// Whether anything stops a launch or a further turn in the repository.
fn pause_of(pass: &Pass, repo: &Repo) -> store::Result<Option<Pause>> {
    if pass
        .jobs(&repo.name)?
        .iter()
        .any(|j| j.state == State::NeedsDecision)
    {
        return Ok(Some(Pause::NeedsDecision));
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
