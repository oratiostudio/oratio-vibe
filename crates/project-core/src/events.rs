//! A read-only feed of GitHub changes for one repository: PR opened, merged or closed unmerged, checks finished on a
//! PR, new commits on the default branch, and the default branch turning green or red.
//!
//! Every call is `gh api --method GET --include [-H "If-None-Match: <etag>"] <endpoint>` with an argv array (no shell)
//! and an endpoint built only from a validated `owner/name` and hex commit ids. An unchanged answer is a 304, which
//! GitHub does not count against the rate limit and which yields no events. Nothing is written anywhere: what was seen
//! lives in [`FeedState`], which the caller keeps in memory or serialises itself.
//!
//! - The first successful read of each thing is a baseline: it is remembered and reports nothing.
//! - A read that fails or is incomplete never counts as green. It is [`CheckState::Unknown`] unless a failure was
//!   already seen, and its ETag is not remembered, so the next poll asks again.
//! - A PR's checks are reported finished only when check runs and commit statuses were both read completely and nothing
//!   is pending. Only the default branch turns red on the first failure.
//! - Green means every check GitHub lists for that commit at that moment finished and at least one succeeded. A check
//!   that has not been registered yet cannot be seen, so this is no substitute for required checks in branch protection.
//! - Events carry numbers and commit ids only, never titles or other repository text.
//! - A rate limit is per account, not per repository: a caller polling several repositories should hold all of them
//!   back when one reports [`PollStatus::RateLimited`].

use crate::git::{find_bin, run_capture};
use crate::remote::split_repo;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Polls of one repository are never closer together than this.
pub const MIN_INTERVAL_SECS: u64 = 60;
const MAX_BACKOFF_SECS: u64 = 3600;
/// A `Retry-After` or reset time further away than this is not believed.
const MAX_WAIT_SECS: u64 = 86_400;
const PER_PAGE_PULLS: usize = 50;
const PER_PAGE_COMMITS: usize = 30;
const PER_PAGE_CHECKS: usize = 100;
const MAX_OPEN_TRACKED: usize = 200;
const MAX_CLOSED_REMEMBERED: usize = 500;
/// Above the number of commits that are looked through, so that in practice only [`settle_merged`] lets one go.
const MAX_MERGED_KEPT: usize = 100;
const MAX_ETAG_LEN: usize = 200;

#[derive(Clone, Debug)]
pub struct Options {
    /// The `gh` program; found on the usual paths when `None`.
    pub gh: Option<PathBuf>,
    /// Raised to [`MIN_INTERVAL_SECS`] if lower.
    pub interval_secs: u64,
    /// Limit for one call.
    pub timeout_secs: u64,
    /// Limit for one poll; what is left waits for the next one.
    pub budget_secs: u64,
    /// Pages read of each list.
    pub max_pages: usize,
    /// Open PRs whose checks are read, most recently updated first.
    pub max_checked_prs: usize,
    pub max_response_bytes: u64,
    /// With less than this much of the hourly limit left, the next poll waits for the limit to start again.
    pub keep_free_percent: u64,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            gh: None,
            interval_secs: MIN_INTERVAL_SECS,
            timeout_secs: 12,
            budget_secs: 90,
            max_pages: 2,
            max_checked_prs: 20,
            max_response_bytes: 4 * 1024 * 1024,
            keep_free_percent: 0,
        }
    }
}

/// The checks of one commit.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum CheckState {
    /// Not read, or not read completely.
    #[default]
    Unknown,
    /// GitHub lists no check run and no commit status.
    NoChecks,
    Pending,
    Passed,
    Failed,
    /// Everything finished as skipped or neutral: nothing failed, but nothing passed either.
    Skipped,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Event {
    PrOpened {
        number: u64,
        head: String,
    },
    #[serde(rename_all = "camelCase")]
    PrMerged {
        number: u64,
        head: String,
        merge_commit: Option<String>,
    },
    /// Closed without being merged.
    PrClosed {
        number: u64,
        head: String,
    },
    /// `outcome` is `Passed`, `Failed` or `Skipped`.
    ChecksFinished {
        number: u64,
        head: String,
        outcome: CheckState,
    },
    /// The default branch has a new head. `count` is the old head's position in the commit list, so it is approximate: a
    /// merge can bring in commits dated before the old head, which are listed below it and not counted. `more` means the
    /// old head was not among those listed (many commits, or rewritten history), so `count` is only what was listed.
    NewCommits {
        head: String,
        count: usize,
        more: bool,
    },
    BranchGreen {
        head: String,
    },
    BranchRed {
        head: String,
    },
}

#[derive(Serialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum PollStatus {
    #[default]
    Polled,
    /// Asked before `next_poll_at`; `gh` was not started.
    NotDue,
    /// GitHub asked to wait, or little of the limit is left; see `next_poll_at`.
    RateLimited,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Poll {
    pub events: Vec<Event>,
    pub status: PollStatus,
    /// False when anything could not be read or a cap was reached; `problems` says what.
    pub complete: bool,
    /// A question failed for another reason than the limit.
    pub failed: bool,
    /// Fixed wording only; nothing `gh` or GitHub printed.
    pub problems: Vec<String>,
    /// Seconds since 1970.
    pub next_poll_at: u64,
}

/// The default branch as of the last poll.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BranchStatus {
    pub head: Option<String>,
    pub checks: CheckState,
}

/// A pull request merged into the default branch.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MergedPull {
    pub number: u64,
    pub merge_commit: String,
    /// When a poll first saw the merge, in seconds since 1970.
    pub seen: u64,
    /// Polls in a row whose commit list did not have the merge commit.
    #[serde(default, skip_serializing_if = "is_zero")]
    missed: u8,
}

fn is_zero(n: &u8) -> bool {
    *n == 0
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
struct Tally {
    total: bool,
    pending: bool,
    failed: bool,
    passed: bool,
    /// More results exist than were read, or one was not understood.
    incomplete: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
struct Source {
    etag: Option<String>,
    tally: Option<Tally>,
}

/// The two places GitHub keeps results: check runs and commit statuses.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
struct CommitChecks {
    runs: Source,
    statuses: Source,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
struct OpenPr {
    head: String,
    updated: String,
    checks: CommitChecks,
    /// The first finished result is remembered without an event (it predates the watch).
    silent: bool,
    reported: Option<CheckState>,
    /// As of the last poll.
    #[serde(skip)]
    current: CheckState,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
struct Pulls {
    baselined: bool,
    open_etag: Option<String>,
    closed_etag: Option<String>,
    /// The open list did not fit in the page limit when last read.
    open_cut: bool,
    open: BTreeMap<u64, OpenPr>,
    /// Closed PRs already dealt with.
    closed: BTreeSet<u64>,
    /// Newest `updated_at` in the closed list; a PR closed before this is history.
    watermark: String,
    /// Highest number in the open list (and, at the baseline, the closed one); a higher one is new.
    max_number: u64,
    /// Kept until the default branch is green with them, or has nothing to wait for.
    merged: Vec<MergedPull>,
    /// Both lists were read by the last poll.
    #[serde(skip)]
    listed: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
struct Branch {
    etag: Option<String>,
    head: Option<String>,
    checks: CommitChecks,
    baselined: bool,
    /// Last decided colour: `true` is green.
    green: Option<bool>,
    /// The newest commits, as of `etag`.
    recent: Vec<String>,
    /// The commit list was read by the last poll.
    #[serde(skip)]
    listed: bool,
    #[serde(skip)]
    current: CheckState,
}

/// What has been seen of one repository.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct FeedState {
    repo: String,
    next_poll_at: u64,
    /// Rate-limit answers in a row.
    strikes: u32,
    pulls: Pulls,
    branch: Branch,
}

impl FeedState {
    /// `Unknown` until a poll has read it, and after any poll that could not.
    pub fn branch(&self) -> BranchStatus {
        BranchStatus {
            head: self.branch.head.clone(),
            checks: self.branch.current,
        }
    }

    /// Number, head commit and checks of each open pull request that is watched. The checks are `Unknown` when the last poll
    /// did not read them, or could not read the list. One that is missing here is past a limit: nothing is known of it.
    pub fn pulls(&self) -> Vec<(u64, String, CheckState)> {
        let state = |pr: &OpenPr| match self.pulls.listed {
            true => pr.current,
            false => CheckState::Unknown,
        };
        self.pulls
            .open
            .iter()
            .map(|(n, pr)| (*n, pr.head.clone(), state(pr)))
            .collect()
    }

    /// Merged into the default branch, which was not seen green with them yet.
    pub fn merged(&self) -> &[MergedPull] {
        &self.pulls.merged
    }

    pub fn repo(&self) -> &str {
        &self.repo
    }

    /// Let the next poll ask at once. For a caller that keeps its own times and holds back all repositories when one is told
    /// to wait.
    pub fn due_now(&mut self) {
        self.next_poll_at = 0;
    }
}

// ---- one call ----

#[derive(Debug)]
struct Response {
    status: u16,
    headers: BTreeMap<String, String>,
    body: String,
}

/// The status line, headers and body that `gh api --include` prints.
fn parse_response(out: &str) -> Option<Response> {
    let mut lines = out.split_inclusive('\n');
    let first = lines.next()?;
    let mut words = first.split_whitespace();
    if !words.next()?.starts_with("HTTP/") {
        return None;
    }
    let status = words.next()?.parse().ok()?;
    let mut used = first.len();
    let mut headers = BTreeMap::new();
    for l in lines {
        used += l.len();
        let l = l.trim_end();
        if l.is_empty() {
            break;
        }
        if let Some((k, v)) = l.split_once(':') {
            headers.insert(k.to_ascii_lowercase(), v.trim().to_string());
        }
    }
    Some(Response {
        status,
        headers,
        body: out[used..].to_string(),
    })
}

fn valid_etag(s: &str) -> bool {
    !s.is_empty() && s.len() <= MAX_ETAG_LEN && s.bytes().all(|b| (b' '..=b'~').contains(&b))
}

fn valid_sha(s: &str) -> bool {
    matches!(s.len(), 40 | 64) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

enum Answer {
    NotModified,
    Fresh {
        body: Value,
        etag: Option<String>,
        more: bool,
    },
}

struct Client<'a> {
    bin: PathBuf,
    opts: &'a Options,
    now: u64,
    started: Instant,
    /// Set once GitHub asks to wait; no further call is made.
    wait_until: Option<u64>,
    limited: bool,
    /// Little of the limit is left until then. This poll goes on; the next one waits.
    low_until: Option<u64>,
    failed: bool,
    go: &'a dyn Fn() -> bool,
    problems: Vec<String>,
}

impl<'a> Client<'a> {
    /// `None` when there is no `gh`.
    fn new(opts: &'a Options, now: u64, go: &'a dyn Fn() -> bool) -> Option<Self> {
        Some(Client {
            bin: opts.gh.clone().or_else(|| find_bin("gh"))?,
            opts,
            now,
            started: Instant::now(),
            wait_until: None,
            limited: false,
            low_until: None,
            failed: false,
            go,
            problems: vec![],
        })
    }

    fn problem(&mut self, what: &str, why: &str) {
        let p = format!("{what}: {why}");
        if !self.problems.contains(&p) {
            self.problems.push(p);
        }
    }

    fn get(&mut self, what: &str, endpoint: &str, etag: Option<&str>) -> Option<Answer> {
        match self.call(endpoint, etag) {
            Ok(a) => Some(a),
            Err(why) => {
                self.problem(what, why);
                None
            }
        }
    }

    fn call(&mut self, endpoint: &str, etag: Option<&str>) -> Result<Answer, &'static str> {
        let answer = self.call_once(endpoint, etag);
        self.failed |= matches!(answer, Err(why) if why != "rate limited" && why != "stopped");
        answer
    }

    fn call_once(&mut self, endpoint: &str, etag: Option<&str>) -> Result<Answer, &'static str> {
        if self.wait_until.is_some() {
            return Err("rate limited");
        }
        if !(self.go)() {
            return Err("stopped");
        }
        if self.started.elapsed() >= Duration::from_secs(self.opts.budget_secs) {
            return Err("out of time");
        }
        let header = etag
            .filter(|e| valid_etag(e))
            .map(|e| format!("If-None-Match: {e}"));
        // the repository was read from a github.com address, and `gh` may be signed in elsewhere
        let mut args = vec!["api", "--method", "GET", "--include"];
        args.extend(["--hostname", "github.com"]);
        if let Some(h) = &header {
            args.extend(["-H", h.as_str()]);
        }
        args.push(endpoint);
        let out = run_capture(
            &self.bin,
            &std::env::temp_dir(),
            &args,
            self.opts.timeout_secs,
            self.opts.max_response_bytes,
        )
        .map_err(|e| match e.as_str() {
            "timed out" => "timed out",
            _ => "gh could not be run",
        })?;
        let r = parse_response(&out.stdout).ok_or("no response from gh")?;
        self.note_limits(&r);
        match r.status {
            304 if header.is_some() => Ok(Answer::NotModified),
            200 if out.truncated => Err("response over the size limit"),
            200 if out.success => Ok(Answer::Fresh {
                body: serde_json::from_str(&r.body).map_err(|_| "malformed JSON")?,
                etag: r.headers.get("etag").filter(|e| valid_etag(e)).cloned(),
                more: r
                    .headers
                    .get("link")
                    .is_some_and(|l| l.contains("rel=\"next\"")),
            }),
            403 | 429 if self.limited => Err("rate limited"),
            401 => Err("not signed in"),
            403 | 404 => Err("not found or no access"),
            _ => Err("GitHub request failed"),
        }
    }

    /// Until when to wait because little of a limit is left.
    fn low(&self, left: u64, all: u64, reset: u64) -> Option<u64> {
        let low = left.saturating_mul(100) < all.saturating_mul(self.opts.keep_free_percent);
        low.then(|| reset.min(self.now.saturating_add(MAX_WAIT_SECS)))
            .filter(|until| *until > self.now)
    }

    fn note_limits(&mut self, r: &Response) {
        let number = |k: &str| r.headers.get(k).and_then(|v| v.parse::<u64>().ok());
        let retry = number("retry-after").map(|s| self.now.saturating_add(s));
        let spent = number("x-ratelimit-remaining") == Some(0);
        let refused = matches!(r.status, 403 | 429)
            && (r.status == 429
                || retry.is_some()
                || spent
                || r.body.to_ascii_lowercase().contains("rate limit"));
        if let (Some(left), Some(all), Some(reset)) = (
            number("x-ratelimit-remaining"),
            number("x-ratelimit-limit"),
            number("x-ratelimit-reset"),
        ) {
            self.low_until = self.low(left, all, reset);
        }
        let reset = number("x-ratelimit-reset").filter(|_| spent);
        if refused {
            self.limited = true;
        }
        if refused || spent || retry.is_some() {
            let until = retry
                .into_iter()
                .chain(reset)
                .max()
                .unwrap_or_else(|| self.now.saturating_add(MIN_INTERVAL_SECS))
                .min(self.now.saturating_add(MAX_WAIT_SECS));
            self.wait_until = Some(self.wait_until.map_or(until, |w| w.max(until)));
        }
    }
}

// ---- pull requests ----

struct PrRow {
    number: u64,
    head: String,
    updated: String,
    closed_at: Option<String>,
    merged: bool,
    merge_commit: Option<String>,
    /// It goes into the default branch.
    main: bool,
}

fn pr_rows(body: &Value) -> Option<Vec<PrRow>> {
    body.as_array()?
        .iter()
        .take(PER_PAGE_PULLS)
        .map(|v| {
            let head = v["head"]["sha"].as_str().filter(|s| valid_sha(s))?;
            let merged = v["merged_at"].as_str().is_some();
            Some(PrRow {
                number: v["number"].as_u64()?,
                head: head.to_string(),
                updated: v["updated_at"].as_str()?.to_string(),
                closed_at: v["closed_at"].as_str().map(String::from),
                merged,
                merge_commit: v["merge_commit_sha"]
                    .as_str()
                    .filter(|s| merged && valid_sha(s))
                    .map(String::from),
                main: v["base"]["ref"]
                    .as_str()
                    .is_some_and(|b| v["base"]["repo"]["default_branch"].as_str() == Some(b)),
            })
        })
        .collect()
}

struct Listing {
    rows: Vec<PrRow>,
    etag: Option<String>,
    /// Pages remain that were wanted but not read.
    cut: bool,
}

/// One list, newest update first, so any change shows on page 1 and that page's ETag covers the list. Further pages are
/// read while `wanted` says the rows may still matter. `Some(None)` is a 304; `None` is a failure.
fn pr_list(
    c: &mut Client,
    slug: &str,
    state: &str,
    etag: Option<&str>,
    wanted: impl Fn(&[PrRow]) -> bool,
) -> Option<Option<Listing>> {
    let what = format!("{state} pull requests");
    let mut all = Listing {
        rows: vec![],
        etag: None,
        cut: false,
    };
    for page in 1..=c.opts.max_pages.max(1) {
        let ep = format!(
            "repos/{slug}/pulls?state={state}&sort=updated&direction=desc&per_page={PER_PAGE_PULLS}&page={page}"
        );
        let (body, tag, more) = match c.get(&what, &ep, etag.filter(|_| page == 1))? {
            Answer::NotModified => return Some(None),
            Answer::Fresh { body, etag, more } => (body, etag, more),
        };
        let Some(rows) = pr_rows(&body) else {
            c.problem(&what, "unexpected response");
            return None;
        };
        if page == 1 {
            all.etag = tag;
        }
        all.cut = more && wanted(&rows);
        all.rows.extend(rows);
        if !all.cut {
            break;
        }
    }
    Some(Some(all))
}

/// Both lists or neither: a failure changes nothing, so the next poll sees the same events.
fn poll_pulls(c: &mut Client, slug: &str, p: &mut Pulls, events: &mut Vec<Event>) {
    p.listed = false;
    for pr in p.open.values_mut() {
        pr.current = CheckState::Unknown;
    }
    let baselined = p.baselined;
    let open_etag = p.open_etag.clone();
    let Some(open) = pr_list(c, slug, "open", open_etag.as_deref(), |_| true) else {
        return;
    };
    let (closed_etag, mark) = (p.closed_etag.clone(), p.watermark.clone());
    let Some(closed) = pr_list(c, slug, "closed", closed_etag.as_deref(), |rows| {
        baselined && rows.last().is_some_and(|r| r.updated >= mark)
    }) else {
        return;
    };
    let before = p.max_number;
    let mut highest = before;
    let mut opened = BTreeSet::new();

    if let Some(open) = open {
        let listed: BTreeSet<u64> = open.rows.iter().map(|r| r.number).collect();
        // oldest first, so events come in number order
        let mut rows = open.rows;
        rows.sort_by_key(|r| r.number);
        for r in rows {
            highest = highest.max(r.number);
            // already reported if it was opened and closed between two earlier polls, then reopened
            let was_closed = p.closed.remove(&r.number);
            match p.open.get_mut(&r.number) {
                Some(known) => {
                    if known.head != r.head {
                        *known = OpenPr {
                            head: r.head,
                            ..Default::default()
                        };
                    }
                    known.updated = r.updated;
                }
                None => {
                    let new = baselined && r.number > before && !was_closed;
                    if new {
                        opened.insert(r.number);
                        events.push(Event::PrOpened {
                            number: r.number,
                            head: r.head.clone(),
                        });
                    }
                    let pr = OpenPr {
                        head: r.head,
                        updated: r.updated,
                        silent: !new,
                        ..Default::default()
                    };
                    p.open.insert(r.number, pr);
                }
            }
        }
        if !open.cut {
            p.open.retain(|n, _| listed.contains(n));
        }
        p.open_etag = open.etag;
        p.open_cut = open.cut;
    }
    // said again on a 304: what is past the limit is still not watched
    if p.open_cut {
        c.problem("open pull requests", "more than the page limit");
    }

    if let Some(closed) = closed {
        if closed.cut {
            c.problem("closed pull requests", "more than the page limit");
        }
        let mut rows = closed.rows;
        rows.sort_by(|a, b| (&a.closed_at, a.number).cmp(&(&b.closed_at, b.number)));
        for r in rows {
            // The closed list is read after the open one, so after the baseline it must not raise the mark: a PR
            // created between the two reads, numbered below one seen here, would then never be reported as opened.
            if !baselined {
                highest = highest.max(r.number);
            }
            if r.updated > p.watermark {
                p.watermark = r.updated.clone();
            }
            p.open.remove(&r.number);
            let fresh = baselined && r.closed_at.as_ref().is_some_and(|t| *t >= mark);
            if !p.closed.insert(r.number) || !fresh {
                continue;
            }
            // opened and closed between two polls, unless the open list of this poll already said so
            if r.number > before && !opened.contains(&r.number) {
                events.push(Event::PrOpened {
                    number: r.number,
                    head: r.head.clone(),
                });
            }
            if let Some(merge_commit) = r.merge_commit.clone().filter(|_| r.main) {
                p.merged.push(MergedPull {
                    number: r.number,
                    merge_commit,
                    seen: c.now,
                    missed: 0,
                });
            }
            events.push(if r.merged {
                Event::PrMerged {
                    number: r.number,
                    head: r.head,
                    merge_commit: r.merge_commit,
                }
            } else {
                Event::PrClosed {
                    number: r.number,
                    head: r.head,
                }
            });
        }
        p.closed_etag = closed.etag;
    }

    p.max_number = highest;
    p.baselined = true;
    p.listed = true;
    let extra = p.merged.len().saturating_sub(MAX_MERGED_KEPT);
    p.merged.drain(..extra);
    while p.closed.len() > MAX_CLOSED_REMEMBERED {
        p.closed.pop_first();
    }
    while p.open.len() > MAX_OPEN_TRACKED {
        let oldest = p.open.iter().min_by(|a, b| a.1.updated.cmp(&b.1.updated));
        let Some(n) = oldest.map(|(n, _)| *n) else {
            break;
        };
        p.open.remove(&n);
    }
}

// ---- checks ----

fn tally_runs(body: &Value, t: &mut Tally) -> Option<usize> {
    let total = body["total_count"].as_u64()?;
    let runs = body["check_runs"].as_array()?;
    t.total |= total > 0;
    for r in runs {
        if r["status"].as_str()? != "completed" {
            t.pending = true;
            continue;
        }
        match r["conclusion"].as_str() {
            Some("success") => t.passed = true,
            Some("neutral" | "skipped") => {}
            Some(
                "failure" | "cancelled" | "timed_out" | "action_required" | "startup_failure"
                | "stale",
            ) => t.failed = true,
            _ => t.incomplete = true,
        }
    }
    Some(runs.len())
}

fn tally_statuses(body: &Value, t: &mut Tally) -> Option<usize> {
    let total = body["total_count"].as_u64()?;
    let statuses = body["statuses"].as_array()?;
    // with no statuses at all, the combined state says "pending"
    if total == 0 {
        return Some(0);
    }
    t.total = true;
    // the combined state covers every status, including any not listed
    match body["state"].as_str()? {
        "success" => t.passed = true,
        "pending" => t.pending = true,
        "failure" | "error" => t.failed = true,
        _ => t.incomplete = true,
    }
    Some(statuses.len())
}

/// The results of one source, or `None` when they could not be read this time.
fn read_source(
    c: &mut Client,
    what: &str,
    endpoint: &str,
    source: &mut Source,
    tally: fn(&Value, &mut Tally) -> Option<usize>,
) -> Option<Tally> {
    let etag = source.tally.and(source.etag.clone());
    let mut t = Tally::default();
    let mut seen = 0;
    let mut first_etag = None;
    for page in 1..=c.opts.max_pages.max(1) {
        let ep = format!("{endpoint}?per_page={PER_PAGE_CHECKS}&page={page}");
        let (body, tag, more) = match c.get(what, &ep, etag.as_deref().filter(|_| page == 1))? {
            Answer::NotModified => return source.tally,
            Answer::Fresh { body, etag, more } => (body, etag, more),
        };
        let Some(n) = tally(&body, &mut t) else {
            c.problem(what, "unexpected response");
            return None;
        };
        seen += n as u64;
        if page == 1 {
            // page 1 alone cannot tell that a later page changed
            first_etag = tag.filter(|_| !more);
        }
        let short = body["total_count"].as_u64().is_some_and(|all| all > seen);
        if !more || page == c.opts.max_pages.max(1) {
            if more || short {
                t.incomplete = true;
                c.problem(what, "more results than were read");
            }
            break;
        }
    }
    *source = Source {
        // a 304 would pass an incomplete read off as a whole one
        etag: first_etag.filter(|_| !t.incomplete),
        tally: Some(t),
    };
    Some(t)
}

/// The checks of a commit, as far as this poll could read them.
struct Checked {
    state: CheckState,
    /// A failure was seen, even while other checks still run.
    failed: bool,
    /// Something was seen still running.
    pending: bool,
    /// Both sources were read completely and nothing is running.
    finished: bool,
}

fn commit_checks(c: &mut Client, slug: &str, sha: &str, s: &mut CommitChecks) -> Checked {
    if !valid_sha(sha) {
        return combine(None, None);
    }
    let base = format!("repos/{slug}/commits/{sha}");
    let runs = read_source(
        c,
        "check runs",
        &format!("{base}/check-runs"),
        &mut s.runs,
        tally_runs,
    );
    let statuses = read_source(
        c,
        "commit statuses",
        &format!("{base}/status"),
        &mut s.statuses,
        tally_statuses,
    );
    combine(runs, statuses)
}

fn combine(a: Option<Tally>, b: Option<Tally>) -> Checked {
    let failed = a.is_some_and(|t| t.failed) || b.is_some_and(|t| t.failed);
    let pending = a.is_some_and(|t| t.pending) || b.is_some_and(|t| t.pending);
    let (Some(a), Some(b)) = (a, b) else {
        let state = if failed {
            CheckState::Failed
        } else {
            CheckState::Unknown
        };
        return Checked {
            state,
            failed,
            pending,
            finished: false,
        };
    };
    let incomplete = a.incomplete || b.incomplete;
    let state = if pending {
        CheckState::Pending
    } else if failed {
        CheckState::Failed
    } else if incomplete {
        CheckState::Unknown
    } else if a.passed || b.passed {
        CheckState::Passed
    } else if a.total || b.total {
        CheckState::Skipped
    } else {
        CheckState::NoChecks
    };
    Checked {
        state,
        failed,
        pending,
        finished: !pending && !incomplete,
    }
}

fn poll_pr_checks(c: &mut Client, slug: &str, p: &mut Pulls, events: &mut Vec<Event>) {
    let mut order: Vec<(String, u64)> = p
        .open
        .iter()
        .map(|(n, pr)| (pr.updated.clone(), *n))
        .collect();
    order.sort_by(|a, b| b.cmp(a));
    if order.len() > c.opts.max_checked_prs {
        c.problem(
            "pull request checks",
            "more open pull requests than the limit",
        );
        order.truncate(c.opts.max_checked_prs);
    }
    for (_, number) in order {
        let Some(pr) = p.open.get_mut(&number) else {
            continue;
        };
        let checked = commit_checks(c, slug, &pr.head, &mut pr.checks);
        pr.current = checked.state;
        // a run seen still going starts over, even if the other source could not be read
        if checked.pending || checked.state == CheckState::NoChecks {
            pr.silent = false;
            pr.reported = None;
        } else if checked.finished {
            let outcome = checked.state;
            if !pr.silent && pr.reported != Some(outcome) {
                events.push(Event::ChecksFinished {
                    number,
                    head: pr.head.clone(),
                    outcome,
                });
            }
            pr.silent = false;
            pr.reported = Some(outcome);
        }
    }
}

// ---- default branch ----

fn poll_branch(c: &mut Client, slug: &str, b: &mut Branch, events: &mut Vec<Event>) {
    b.current = CheckState::Unknown;
    b.listed = false;
    // with no `sha` parameter GitHub lists the default branch, so no branch name has to go into the address
    let ep = format!("repos/{slug}/commits?per_page={PER_PAGE_COMMITS}");
    let etag = b.head.as_ref().and(b.etag.clone());
    match c.get("default branch", &ep, etag.as_deref()) {
        None => return,
        Some(Answer::NotModified) => {}
        Some(Answer::Fresh { body, etag, .. }) => {
            let shas: Option<Vec<&str>> = body.as_array().and_then(|a| {
                a.iter()
                    .take(PER_PAGE_COMMITS)
                    .map(|v| v["sha"].as_str().filter(|s| valid_sha(s)))
                    .collect()
            });
            let Some((shas, head)) = shas.and_then(|s| s.first().map(|h| (s.clone(), *h))) else {
                c.problem("default branch", "unexpected response");
                return;
            };
            if b.head.as_deref() != Some(head) {
                if let Some(old) = &b.head {
                    let at = shas.iter().position(|s| s == old);
                    events.push(Event::NewCommits {
                        head: head.to_string(),
                        count: at.unwrap_or(shas.len()),
                        more: at.is_none(),
                    });
                }
                b.head = Some(head.to_string());
                b.checks = CommitChecks::default();
            }
            b.recent = shas.iter().map(|s| s.to_string()).collect();
            b.etag = etag;
        }
    }
    b.listed = true;
    let Some(head) = b.head.clone() else {
        return;
    };
    let checked = commit_checks(c, slug, &head, &mut b.checks);
    // one failure is enough for red, even while other checks still run; green needs them all
    b.current = if checked.failed {
        CheckState::Failed
    } else {
        checked.state
    };
    let colour = match b.current {
        CheckState::Unknown => return,
        CheckState::Passed => Some(true),
        CheckState::Failed => Some(false),
        _ => None,
    };
    if let Some(green) = colour {
        if b.baselined && b.green != Some(green) {
            events.push(if green {
                Event::BranchGreen { head }
            } else {
                Event::BranchRed { head }
            });
        }
        b.green = Some(green);
    }
    b.baselined = true;
}

/// Let go of merges that wait for nothing any more. Called with the branch just read and before new merges are added, since
/// the branch is read first: a merge seen in this poll may be newer than it.
fn settle_merged(merged: &mut Vec<MergedPull>, b: &Branch) {
    if !b.listed {
        return;
    }
    let done = matches!(
        b.current,
        CheckState::Passed | CheckState::Skipped | CheckState::NoChecks
    );
    merged.retain_mut(|m| {
        if b.recent.contains(&m.merge_commit) {
            m.missed = 0;
            return !done;
        }
        // too far back to tell, or taken out again
        m.missed += 1;
        m.missed < 2
    });
}

// ---- the poll ----

/// Ask GitHub what changed in `repo` (`owner/name`) since the last poll held in `state`. `now` is seconds since 1970.
/// The only error is a name that is not a valid `owner/name`; everything else is reported in the [`Poll`].
pub fn poll(repo: &str, state: &mut FeedState, now: u64, opts: &Options) -> Result<Poll, String> {
    poll_while(repo, state, now, opts, &|| true)
}

/// [`poll`], but nothing more is asked once `go` says no. It is asked before every call.
pub fn poll_while(
    repo: &str,
    state: &mut FeedState,
    now: u64,
    opts: &Options,
    go: &dyn Fn() -> bool,
) -> Result<Poll, String> {
    if split_repo(repo).is_none() {
        return Err("that is not an owner/name repository".into());
    }
    if !state.repo.eq_ignore_ascii_case(repo) {
        *state = FeedState {
            repo: repo.to_string(),
            ..Default::default()
        };
    }
    let mut res = Poll::default();
    // a time further off than any wait we set means the clock moved; do not stay stuck
    if now < state.next_poll_at && state.next_poll_at - now <= MAX_WAIT_SECS {
        res.status = PollStatus::NotDue;
        res.next_poll_at = state.next_poll_at;
        return Ok(res);
    }
    let interval = opts.interval_secs.max(MIN_INTERVAL_SECS);
    state.next_poll_at = now.saturating_add(interval);
    let Some(mut c) = Client::new(opts, now, go) else {
        state.branch.current = CheckState::Unknown;
        state.pulls.listed = false;
        res.problems.push("gh: not found".into());
        res.next_poll_at = state.next_poll_at;
        return Ok(res);
    };
    // branch first: it is the cheapest and matters most when the limit or the budget runs short
    poll_branch(&mut c, repo, &mut state.branch, &mut res.events);
    settle_merged(&mut state.pulls.merged, &state.branch);
    poll_pulls(&mut c, repo, &mut state.pulls, &mut res.events);
    poll_pr_checks(&mut c, repo, &mut state.pulls, &mut res.events);

    if let Some(until) = c.wait_until {
        // each refusal in a row doubles the shortest wait
        if c.limited {
            state.strikes = state.strikes.saturating_add(1);
        }
        let floor = if c.limited {
            (interval << (state.strikes - 1).min(6)).min(MAX_BACKOFF_SECS)
        } else {
            interval
        };
        state.next_poll_at = until.max(now.saturating_add(floor));
        res.status = PollStatus::RateLimited;
    } else {
        state.strikes = 0;
        if let Some(until) = c.low_until {
            state.next_poll_at = state.next_poll_at.max(until);
            res.status = PollStatus::RateLimited;
        }
    }
    res.failed = c.failed;
    res.complete = c.problems.is_empty();
    res.problems = c.problems;
    res.next_poll_at = state.next_poll_at;
    Ok(res)
}

/// Until when to wait because little is left of the other hourly limit, the one `gh pr list`, `gh issue list` and `gh repo view`
/// use. The question counts against neither. `None` when enough is left, or it could not be read.
pub(crate) fn graphql_low(opts: &Options, now: u64, go: &dyn Fn() -> bool) -> Option<u64> {
    let mut c = Client::new(opts, now, go)?;
    let Ok(Answer::Fresh { body, .. }) = c.call("rate_limit", None) else {
        return None;
    };
    let of = &body["resources"]["graphql"];
    c.low(
        of["remaining"].as_u64()?,
        of["limit"].as_u64()?,
        of["reset"].as_u64()?,
    )
}

#[cfg(all(test, unix))]
#[path = "events_tests.rs"]
pub(crate) mod tests;
