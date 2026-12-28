//! Which coding agent works where: the metadata of a repository's pull requests, commits and branches, classified with
//! [`crate::agents`] and counted per agent (spec: docs/specs/lead-runner.md, sections 4.7 and 6).
//!
//! Read-only like the rest of the crate: `git` query commands, and `gh api --method GET` with fixed endpoints and an argv
//! array (no shell). Commit messages and pull request bodies are read only to look for the signals; neither is kept.
//! The result is for reporting and **never grants trust** (see [`crate::agents`]).

use crate::agents::{
    classify, roll_up, Account, Agent, Attribution, Classification, Confidence, Kind, Role,
    Signals, Trailer,
};
use crate::git::{self, find_bin};
use crate::memo::Memo;
use crate::model::{Item, Project, State};
use crate::saved::{Saved, Store};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Pull requests read per repository, most recently updated first.
pub const MAX_PULLS: usize = 30;
/// Commits read from the local branches.
pub const MAX_LOCAL_COMMITS: usize = 300;
/// Commits read per pull request (one page).
const MAX_PULL_COMMITS: usize = 100;
/// Pages of the issue list read while looking for the listed pull requests' apps.
const MAX_ISSUE_PAGES: u32 = 5;
const ISSUES_PER_PAGE: usize = 100;
const TIMEOUT_SECS: u64 = 12;
const WORKERS: usize = 4;

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum PullState {
    Open,
    Merged,
    /// Closed without being merged.
    Abandoned,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PullRecord {
    pub number: u32,
    /// Text from the repository: callers withhold it for a private one.
    pub title: String,
    pub branch: String,
    pub url: String,
    pub state: PullState,
    pub commits: usize,
    /// False when the commits could not be read, so the attribution may be missing signals.
    pub commits_read: bool,
    /// Seconds since the Unix epoch.
    pub merged_at: Option<i64>,
    /// From the first commit to the merge.
    pub lead_time_secs: Option<i64>,
    /// The pull request's own signals and its commits', rolled up.
    pub agents: Vec<Attribution>,
    pub conflict: bool,
}

/// What one agent did in one repository.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AgentSummary {
    pub agent: Agent,
    /// `authored` when it made anything here, else `involved`.
    pub role: Role,
    /// The strongest claim for that role.
    pub confidence: Confidence,
    /// Pull requests it authored: `open` + `merged` + `abandoned`.
    pub pulls_opened: u32,
    pub pulls_open: u32,
    pub pulls_merged: u32,
    pub pulls_abandoned: u32,
    /// Pull requests it took part in without authoring.
    pub pulls_involved: u32,
    pub commits: u32,
    /// Branches with no listed pull request.
    pub branches: u32,
    /// Median over its merged pull requests.
    pub lead_time_secs: Option<i64>,
    /// Finished roadmap rows that cite one of its merged pull requests.
    pub items_delivered: u32,
}

/// Records with no agent signal. Unknown, not "a person".
#[derive(Serialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Unknown {
    pub pulls: u32,
    pub commits: u32,
    pub branches: u32,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RepoActivity {
    /// `ok` | `partial` | `off` | `no-remote` | `no-gh` | `remote-only` | `error: ...`
    pub github: String,
    pub agents: Vec<AgentSummary>,
    pub pulls: Vec<PullRecord>,
    pub unknown: Unknown,
    /// Records where the signals name more than one author.
    pub conflicts: u32,
    /// More pull requests or commits exist than were read.
    pub limited: bool,
    /// The pull request list was cut at [`MAX_PULLS`], so an older one can be missing.
    #[serde(skip)]
    pub older_pulls: bool,
    /// When the list was cut: the oldest update time of those listed. A pull request left out was last updated before
    /// it, so every merge after it is in [`RepoActivity::pulls`].
    #[serde(skip)]
    pub pulls_since: Option<i64>,
}

impl RepoActivity {
    /// Did GitHub answer as fully as it was asked? A partial or failed read is worth asking again.
    pub fn complete(&self) -> bool {
        self.github != "partial" && !self.github.starts_with("error")
    }
}

/// Author time, and a digest of the author address and the message. A rebase or cherry-pick keeps both and changes the
/// SHA.
type Work = (i64, String);

/// What is kept of one commit: no message, name or address. This is also the form [`crate::saved`] stores.
#[derive(Serialize, Deserialize, Debug, Default)]
struct CommitRecord {
    sha: String,
    /// Author time, seconds since the Unix epoch.
    time: Option<i64>,
    work: Option<Work>,
    found: Classification,
}

fn work(email: Option<&str>, time: Option<i64>, message: &str) -> Option<Work> {
    let mut hash = Sha256::new();
    hash.update(email?);
    // line by line, so that line endings and a trailing newline do not matter
    for line in message.trim_end().lines() {
        hash.update([0]);
        hash.update(line);
    }
    let digest = hash
        .finalize()
        .iter()
        .take(12)
        .map(|b| format!("{b:02x}"))
        .collect();
    Some((time?, digest))
}

struct RawPull {
    record: PullRecord,
    signals: Signals,
    merge_sha: Option<String>,
    merged_at: Option<i64>,
    updated_at: Option<i64>,
    commits: Vec<CommitRecord>,
    /// Every commit of the pull request was read, not only the first page.
    whole: bool,
}

/// `YYYY-MM-DDTHH:MM:SSZ` (the form GitHub gives) as seconds since the Unix epoch.
pub(crate) fn parse_iso(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() != 20 || b[19] != b'Z' || b[10] != b'T' {
        return None;
    }
    let n = |from: usize, to: usize| s.get(from..to)?.parse::<i64>().ok();
    let (y, m, d) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
    let y = y - i64::from(m <= 2);
    let (era, yoe) = (y.div_euclid(400), y.rem_euclid(400));
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    Some(days * 86_400 + n(11, 13)? * 3600 + n(14, 16)? * 60 + n(17, 19)?)
}

/// The `Key: Name <email>` lines of the last paragraph.
fn trailers(message: &str) -> Vec<Trailer> {
    let lines: Vec<&str> = message.trim_end().lines().collect();
    let start = lines
        .iter()
        .rposition(|l| l.trim().is_empty())
        .map(|i| i + 1)
        // a message that is one paragraph is all subject
        .unwrap_or(lines.len());
    lines[start..]
        .iter()
        .filter_map(|line| {
            let (key, value) = line.split_once(':')?;
            if key.is_empty() || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
                return None;
            }
            let value = value.trim();
            let (name, email) = match value.split_once('<') {
                Some((n, rest)) => (n.trim(), rest.split('>').next()),
                None => (value, None),
            };
            Some(Trailer {
                key: key.to_string(),
                name: Some(name.to_string()).filter(|n| !n.is_empty()),
                email: email.map(str::to_string),
            })
        })
        .collect()
}

/// Set the flags read from free text. The text itself is not kept.
pub(crate) fn text_flags(s: &mut Signals, text: &str) {
    // only a line of its own: a sentence that mentions the footer is not the footer
    s.has_generated_footer = text.lines().any(|l| {
        let l = l.trim_start_matches(|c: char| !c.is_ascii_alphanumeric());
        l.starts_with("Generated with [Claude Code](")
            || l.trim_end() == "Generated with Claude Code"
    });
    s.has_session_link = text.contains("https://claude.ai/code/session_");
    s.has_cursor_link = text.contains("https://cursor.com/agents/")
        || text.contains("https://cursor.com/background-agent");
}

pub(crate) fn commit_signals(message: &str) -> Signals {
    let mut s = Signals {
        trailers: trailers(message),
        ..Signals::default()
    };
    text_flags(&mut s, message);
    s
}

fn account(v: &Value) -> Option<Account> {
    Some(Account {
        login: Some(v["login"].as_str()?.to_string()),
        account_type: v["type"].as_str().unwrap_or("").to_string(),
    })
}

fn text(v: &Value) -> Option<String> {
    v.as_str().filter(|s| !s.is_empty()).map(str::to_string)
}

/// The commits of the local and remote-tracking branches.
fn local_commits(root: &Path) -> Vec<CommitRecord> {
    let limit = MAX_LOCAL_COMMITS.to_string();
    let Ok(out) = git::run(
        root,
        &[
            "log",
            "--branches",
            "--remotes",
            "-n",
            &limit,
            "--no-show-signature",
            "--format=%x00%H%x1f%ae%x1f%ce%x1f%at%x1f%B",
        ],
    ) else {
        return vec![];
    };
    out.split('\0')
        .filter_map(|entry| {
            let mut f = entry.splitn(5, '\u{1f}');
            let (sha, author, committer, time, message) =
                (f.next()?, f.next()?, f.next()?, f.next()?, f.next()?);
            let mut signals = commit_signals(message);
            signals.author_email = Some(author.to_string());
            signals.committer_email = Some(committer.to_string());
            let time = time.parse().ok();
            Some(CommitRecord {
                sha: sha.to_string(),
                time,
                work: work(Some(author), time, message),
                found: classify(Kind::Commit, &signals),
            })
        })
        .collect()
}

/// Names of the local and remote-tracking branches, without the default ones.
fn local_branches(root: &Path) -> Vec<String> {
    let default = git::run(
        root,
        &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"],
    )
    .map(|s| s.trim().trim_start_matches("origin/").to_string())
    .unwrap_or_default();
    let Ok(out) = git::run(
        root,
        &[
            "for-each-ref",
            "--format=%(refname)",
            "refs/heads",
            "refs/remotes",
        ],
    ) else {
        return vec![];
    };
    let mut names: Vec<String> = out
        .lines()
        .filter_map(|r| {
            r.strip_prefix("refs/heads/").or_else(|| {
                r.strip_prefix("refs/remotes/")?
                    .split_once('/')
                    .map(|(_, b)| b)
            })
        })
        .filter(|b| {
            ![
                "HEAD",
                "main",
                "master",
                "trunk",
                "develop",
                default.as_str(),
            ]
            .contains(b)
        })
        .map(str::to_string)
        .collect();
    names.sort();
    names.dedup();
    names
}

/// `owner/name` of the `origin` remote, safe to put in an API path.
fn slug(root: &Path) -> Option<String> {
    let url = git::run(root, &["remote", "get-url", "origin"]).ok()?;
    let slug = crate::links::remote_slug(&url)?;
    slug.split('/')
        .all(|part| part != "." && part != "..")
        .then_some(slug)
}

type Fetch<'a> = dyn Fn(&str) -> Result<String, String> + Sync + 'a;

fn get_list(fetch: &Fetch, endpoint: &str) -> Result<Vec<Value>, String> {
    let out = fetch(endpoint)?;
    match serde_json::from_str(&out) {
        Ok(Value::Array(a)) => Ok(a),
        _ => Err("unexpected response".into()),
    }
}

fn pull_commit(v: &Value) -> Option<CommitRecord> {
    let message = v["commit"]["message"].as_str().unwrap_or("");
    let mut signals = commit_signals(message);
    signals.author = account(&v["author"]);
    signals.committer = account(&v["committer"]);
    signals.author_email = text(&v["commit"]["author"]["email"]);
    signals.committer_email = text(&v["commit"]["committer"]["email"]);
    let time = v["commit"]["author"]["date"].as_str().and_then(parse_iso);
    Some(CommitRecord {
        sha: v["sha"].as_str()?.to_string(),
        time,
        work: work(signals.author_email.as_deref(), time, message),
        found: classify(Kind::Commit, &signals),
    })
}

fn raw_pull(v: &Value, apps: &HashMap<u32, String>) -> Option<RawPull> {
    let number = u32::try_from(v["number"].as_u64()?).ok()?;
    let merged_at = v["merged_at"].as_str().and_then(parse_iso);
    let state = if !v["merged_at"].is_null() {
        PullState::Merged
    } else if v["state"].as_str() == Some("open") {
        PullState::Open
    } else {
        PullState::Abandoned
    };
    let branch = v["head"]["ref"].as_str().unwrap_or("").to_string();
    let mut signals = Signals {
        author: account(&v["user"]),
        branch: Some(branch.clone()),
        app_slug: apps.get(&number).cloned(),
        ..Signals::default()
    };
    text_flags(&mut signals, v["body"].as_str().unwrap_or(""));
    Some(RawPull {
        record: PullRecord {
            number,
            title: v["title"].as_str().unwrap_or("").to_string(),
            branch,
            url: v["html_url"].as_str().unwrap_or("").to_string(),
            state,
            commits: 0,
            commits_read: false,
            merged_at,
            lead_time_secs: None,
            agents: vec![],
            conflict: false,
        },
        signals,
        // for an open pull request this is GitHub's test merge, which is on no branch
        merge_sha: merged_at.and_then(|_| text(&v["merge_commit_sha"])),
        merged_at,
        updated_at: v["updated_at"].as_str().and_then(parse_iso),
        commits: vec![],
        whole: false,
    })
}

fn past(deadline: Option<Instant>) -> bool {
    deadline.is_some_and(|d| Instant::now() >= d)
}

/// The time limit of one `gh` call: never much past the deadline.
fn call_secs(deadline: Option<Instant>) -> u64 {
    deadline.map_or(TIMEOUT_SECS, |d| {
        d.saturating_duration_since(Instant::now())
            .as_secs()
            .clamp(1, TIMEOUT_SECS)
    })
}

/// The pull requests and their commits, and whether everything asked for was answered and whether more exists.
fn github_pulls(
    fetch: &Fetch,
    slug: &str,
    deadline: Option<Instant>,
    saved: Option<&Saved>,
) -> Result<(Vec<RawPull>, bool, bool), String> {
    let list = get_list(
        fetch,
        &format!("repos/{slug}/pulls?state=all&sort=updated&direction=desc&per_page={MAX_PULLS}"),
    )?;
    let mut complete = true;
    let mut limited = list.len() >= MAX_PULLS;
    // only the issue list says which app a pull request was made through; it mixes in issues, so page until all are seen
    let mut apps = HashMap::new();
    let mut wanted: HashSet<u64> = list.iter().filter_map(|v| v["number"].as_u64()).collect();
    for page in 1..=MAX_ISSUE_PAGES {
        if wanted.is_empty() {
            break;
        }
        if past(deadline) {
            complete = false;
            break;
        }
        let ep = format!("repos/{slug}/issues?state=all&sort=updated&direction=desc&per_page={ISSUES_PER_PAGE}&page={page}");
        let Ok(issues) = get_list(fetch, &ep) else {
            complete = false;
            break;
        };
        for i in issues.iter().filter(|i| !i["pull_request"].is_null()) {
            let Some(n) = i["number"].as_u64() else {
                continue;
            };
            wanted.remove(&n);
            if let (Ok(n), Some(app)) = (
                u32::try_from(n),
                text(&i["performed_via_github_app"]["slug"]),
            ) {
                apps.insert(n, app);
            }
        }
        if issues.len() < ISSUES_PER_PAGE {
            break;
        }
        limited |= page == MAX_ISSUE_PAGES && !wanted.is_empty();
    }
    let pulls: Vec<RawPull> = list.iter().filter_map(|v| raw_pull(v, &apps)).collect();
    // the commits of a pull request are those between these two commits, so under both they cannot change
    let ends: HashMap<u32, (String, String)> = list
        .iter()
        .filter_map(|v| {
            let number = u32::try_from(v["number"].as_u64()?).ok()?;
            Some((number, (text(&v["head"]["sha"])?, text(&v["base"]["sha"])?)))
        })
        .collect();
    let queue = Mutex::new(
        pulls
            .iter()
            .map(|p| p.record.number)
            .enumerate()
            // taken from the front, so the most recently updated are read first
            .collect::<VecDeque<_>>(),
    );
    let read = Mutex::new(HashMap::new());
    std::thread::scope(|s| {
        for _ in 0..WORKERS {
            s.spawn(|| loop {
                let Some((i, n)) = queue.lock().unwrap().pop_front() else {
                    break;
                };
                let key = ends
                    .get(&n)
                    .map(|(head, base)| format!("commits:{n}:{head}:{base}"));
                let kept = saved.zip(key.as_deref()).and_then(|(s, k)| s.get(k));
                if let Some(commits) = kept {
                    read.lock().unwrap().insert(i, (commits, true));
                    continue;
                }
                if past(deadline) {
                    break;
                }
                let ep = format!("repos/{slug}/pulls/{n}/commits?per_page={MAX_PULL_COMMITS}");
                if let Ok(rows) = get_list(fetch, &ep) {
                    let whole = rows.len() < MAX_PULL_COMMITS;
                    let commits: Vec<CommitRecord> = rows.iter().filter_map(pull_commit).collect();
                    // keep it only when it is all of them, up to the head it is stored under: the branch may have
                    // moved since the list was read
                    let ends_at_head = ends
                        .get(&n)
                        .zip(commits.last())
                        .is_some_and(|((head, _), c)| *head == c.sha);
                    if whole && ends_at_head && commits.len() == rows.len() {
                        if let (Some(s), Some(k)) = (saved, key.as_deref()) {
                            s.put(k, &commits);
                        }
                    }
                    read.lock().unwrap().insert(i, (commits, whole));
                }
            });
        }
    });
    let mut read = read.into_inner().unwrap();
    let pulls = pulls
        .into_iter()
        .enumerate()
        .map(|(i, mut p)| {
            match read.remove(&i) {
                Some((commits, whole)) => {
                    p.whole = whole;
                    limited |= !p.whole;
                    p.commits = commits;
                    p.record.commits_read = true;
                }
                None => complete = false,
            }
            p
        })
        .collect();
    Ok((pulls, complete, limited))
}

/// The activity of one repository. `use_gh` off, or no GitHub remote, leaves the local commits and branches. Past `deadline`
/// nothing more is asked of GitHub and the answer says `partial`. Everything is read now: nothing is taken from a cache.
pub fn read(p: &Project, use_gh: bool, deadline: Option<Instant>) -> RepoActivity {
    let gh = find_bin("gh");
    let fetch = |endpoint: &str| match &gh {
        Some(gh) => ask(gh, Path::new(&p.path), endpoint, deadline),
        None => Err("gh not found".into()),
    };
    read_with(p, off(p, use_gh, &gh, deadline), deadline, &fetch, None)
}

/// How a page read may reuse what was already asked.
pub struct Reuse<'a> {
    pub memo: &'a Memo,
    /// The oldest answer accepted. Zero reads everything again.
    pub max_age: Duration,
    pub store: Option<Store<'a>>,
}

/// As [`read`], for the window's pages only (never for the command line, MCP or anything that acts): GitHub's answers
/// are shared between pages through [`Memo`], and commits that cannot change through [`crate::saved`]. Local git is
/// always read now. The second value is when the oldest answer used was read, in milliseconds since the Unix epoch.
pub fn read_reusing(
    p: &Project,
    use_gh: bool,
    deadline: Option<Instant>,
    reuse: &Reuse,
) -> (RepoActivity, i64) {
    let asked = Instant::now();
    let gh = find_bin("gh");
    let oldest = Mutex::new(SystemTime::now());
    // a repository that moved asks again, whatever is held
    let moved = stamp(p);
    let fetch = |endpoint: &str| {
        let Some(gh) = &gh else {
            return Err("gh not found".to_string());
        };
        let key = format!("{moved}\n{endpoint}");
        let (out, at) = reuse.memo.get(&key, asked, reuse.max_age, || {
            let out = ask(gh, Path::new(&p.path), endpoint, deadline)?;
            // anything but a list is a failure, and failures are not kept
            serde_json::from_str::<Vec<serde::de::IgnoredAny>>(&out)
                .map_err(|_| "unexpected response".to_string())?;
            Ok(out)
        })?;
        if let Ok(mut oldest) = oldest.lock() {
            *oldest = at.min(*oldest);
        }
        Ok(out)
    };
    let off = off(p, use_gh, &gh, deadline);
    let saved = reuse
        .store
        .filter(|_| off.is_none() && p.git)
        .and_then(|s| Some(s.open(&slug(Path::new(&p.path))?)));
    let activity = read_with(p, off, deadline, &fetch, saved.as_ref());
    if let Some(s) = &saved {
        s.save();
    }
    let at = oldest.into_inner().unwrap_or_else(|e| e.into_inner());
    let millis = at
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64);
    (activity, millis)
}

/// What the last scan saw of the repository's commits, branches and open pull requests.
fn stamp(p: &Project) -> String {
    let seen = serde_json::json!([
        p.path,
        p.head,
        p.branch,
        p.last_commit_ts,
        p.branches,
        p.prs,
    ]);
    Sha256::digest(seen.to_string().as_bytes())
        .iter()
        .take(12)
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn ask(
    gh: &Path,
    root: &Path,
    endpoint: &str,
    deadline: Option<Instant>,
) -> Result<String, String> {
    git::run_timeout(
        gh,
        root,
        &["api", "--method", "GET", endpoint],
        call_secs(deadline),
    )
}

/// Why GitHub is not asked, if it is not.
fn off(
    p: &Project,
    use_gh: bool,
    gh: &Option<std::path::PathBuf>,
    deadline: Option<Instant>,
) -> Option<&'static str> {
    if p.remote_only {
        Some("remote-only")
    } else if !use_gh {
        Some("off")
    } else if gh.is_none() {
        Some("no-gh")
    } else if past(deadline) {
        // the call's time is spent: ask nothing more for this repository
        Some("partial")
    } else {
        None
    }
}

fn read_with(
    p: &Project,
    off: Option<&str>,
    deadline: Option<Instant>,
    fetch: &Fetch,
    saved: Option<&Saved>,
) -> RepoActivity {
    let root = Path::new(&p.path);
    // a repository that is not checked out has no folder, so nothing is run for it
    let local = !p.remote_only && p.git;
    let (mut pulls, mut limited) = (vec![], false);
    let mut older_pulls = false;
    let mut pulls_since = None;
    let github = match (off, local.then(|| slug(root)).flatten()) {
        (Some(why), _) => why.to_string(),
        (None, None) => "no-remote".to_string(),
        (None, Some(slug)) => match github_pulls(fetch, &slug, deadline, saved) {
            Ok((found, complete, more)) => {
                older_pulls = found.len() >= MAX_PULLS;
                pulls_since = found
                    .iter()
                    .filter_map(|p| p.updated_at)
                    .min()
                    .filter(|_| older_pulls);
                pulls = found;
                limited = more;
                if complete { "ok" } else { "partial" }.to_string()
            }
            // a call cut short by the deadline is not a fault of the repository
            Err(_) if past(deadline) => "partial".to_string(),
            Err(e) => format!("error: {e}"),
        },
    };
    let (commits, branches) = if local {
        (local_commits(root), local_branches(root))
    } else {
        (vec![], vec![])
    };
    limited |= commits.len() >= MAX_LOCAL_COMMITS;
    RepoActivity {
        older_pulls,
        pulls_since,
        ..assemble(&p.items, github, limited, pulls, commits, branches)
    }
}

#[derive(Default)]
struct Tally {
    authored: Option<Confidence>,
    involved: Option<Confidence>,
    open: u32,
    merged: u32,
    abandoned: u32,
    pulls_involved: u32,
    commits: u32,
    branches: u32,
    lead: Vec<i64>,
    delivered: HashSet<usize>,
}

impl Tally {
    fn claim(&mut self, a: &Attribution) {
        let best = match a.role {
            Role::Authored => &mut self.authored,
            Role::Involved => &mut self.involved,
        };
        *best = (*best).max(Some(a.confidence));
    }
}

fn median(v: &mut [i64]) -> Option<i64> {
    v.sort_unstable();
    // none for an empty list, before the subtraction below
    let high = *v.get(v.len() / 2)?;
    Some((v[(v.len() - 1) / 2] + high) / 2)
}

fn assemble(
    items: &[Item],
    github: String,
    limited: bool,
    pulls: Vec<RawPull>,
    commits: Vec<CommitRecord>,
    branches: Vec<String>,
) -> RepoActivity {
    let mut by: BTreeMap<Agent, Tally> = BTreeMap::new();
    let mut unknown = Unknown::default();
    let mut conflicts = 0;
    let mut shas: HashSet<String> = HashSet::new();
    let mut works: HashSet<Work> = HashSet::new();
    // false for a commit already counted, under this SHA or as a rebased copy
    let mut first_time = |shas: &mut HashSet<String>, c: &CommitRecord| {
        let new_sha = shas.insert(c.sha.clone());
        let new_work = c.work.clone().map(|w| works.insert(w));
        new_sha && new_work != Some(false)
    };
    let mut heads: HashSet<String> = HashSet::new();
    let mut records = vec![];
    // one commit counts once, however many pull requests carry it
    let mut count_commit = |by: &mut BTreeMap<Agent, Tally>, c: &Classification| {
        if c.agents.is_empty() {
            unknown.commits += 1;
        }
        for a in &c.agents {
            let t = by.entry(a.agent).or_default();
            t.claim(a);
            t.commits += u32::from(a.role == Role::Authored);
        }
    };
    let mut unknown_pulls = 0;
    for raw in pulls {
        let mut record = raw.record;
        heads.insert(record.branch.clone());
        let mut parts = vec![classify(Kind::PullRequest, &raw.signals)];
        for c in &raw.commits {
            let found = c.found.clone();
            if first_time(&mut shas, c) {
                count_commit(&mut by, &found);
                conflicts += u32::from(found.conflict);
            }
            parts.push(found);
        }
        // with commits unread, the squash or merge commit is the only place their signals can still be seen
        if raw.whole {
            shas.extend(raw.merge_sha);
        }
        let all = roll_up(&parts);
        record.commits = raw.commits.len();
        record.lead_time_secs = raw
            .merged_at
            .zip(raw.commits.iter().filter_map(|c| c.time).min())
            .map(|(merged, first)| (merged - first).max(0));
        if all.agents.is_empty() {
            unknown_pulls += 1;
        }
        conflicts += u32::from(all.conflict);
        for a in &all.agents {
            let t = by.entry(a.agent).or_default();
            t.claim(a);
            if a.role == Role::Involved {
                t.pulls_involved += 1;
                continue;
            }
            match record.state {
                PullState::Open => t.open += 1,
                PullState::Abandoned => t.abandoned += 1,
                PullState::Merged => {
                    t.merged += 1;
                    t.lead.extend(record.lead_time_secs);
                    t.delivered.extend(
                        items
                            .iter()
                            .enumerate()
                            .filter(|(_, i)| {
                                i.state == State::Done && i.refs.contains(&record.number)
                            })
                            .map(|(n, _)| n),
                    );
                }
            }
        }
        record.agents = all.agents;
        record.conflict = all.conflict;
        records.push(record);
    }
    for c in commits {
        if first_time(&mut shas, &c) {
            let found = c.found;
            conflicts += u32::from(found.conflict);
            count_commit(&mut by, &found);
        }
    }
    unknown.pulls = unknown_pulls;
    for branch in branches.into_iter().filter(|b| !heads.contains(b)) {
        let found = classify(
            Kind::Branch,
            &Signals {
                branch: Some(branch),
                ..Signals::default()
            },
        );
        if found.agents.is_empty() {
            unknown.branches += 1;
        }
        for a in &found.agents {
            let t = by.entry(a.agent).or_default();
            t.claim(a);
            t.branches += 1;
        }
    }
    let mut agents: Vec<AgentSummary> = by
        .into_iter()
        .filter_map(|(agent, mut t)| {
            let (role, confidence) = match (t.authored, t.involved) {
                (Some(c), _) => (Role::Authored, c),
                (None, Some(c)) => (Role::Involved, c),
                (None, None) => return None,
            };
            Some(AgentSummary {
                agent,
                role,
                confidence,
                pulls_opened: t.open + t.merged + t.abandoned,
                pulls_open: t.open,
                pulls_merged: t.merged,
                pulls_abandoned: t.abandoned,
                pulls_involved: t.pulls_involved,
                commits: t.commits,
                branches: t.branches,
                lead_time_secs: median(&mut t.lead),
                items_delivered: t.delivered.len() as u32,
            })
        })
        .collect();
    agents.sort_by_key(|a| std::cmp::Reverse((a.role, a.pulls_opened, a.commits)));
    RepoActivity {
        github,
        agents,
        pulls: records,
        unknown,
        conflicts,
        limited,
        older_pulls: false,
        pulls_since: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::process::Command;

    fn git(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@example.invalid",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}");
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    const CLAUDE: &str = "Co-Authored-By: Claude Sonnet 5.6 <noreply@anthropic.com>";

    fn repo() -> (tempfile::TempDir, Project) {
        let t = tempfile::tempdir().unwrap();
        let r = t.path();
        git(r, &["init", "-q", "-b", "main"]);
        git(r, &["commit", "-q", "--allow-empty", "-m", "by hand"]);
        git(
            r,
            &[
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                &format!("helped\n\n{CLAUDE}"),
            ],
        );
        git(r, &["branch", "cursor/thing"]);
        git(r, &["branch", "feature"]);
        git(
            r,
            &[
                "remote",
                "add",
                "origin",
                "https://github.com/example/repo.git",
            ],
        );
        let p = Project {
            path: r.to_string_lossy().into_owned(),
            git: true,
            ..Default::default()
        };
        (t, p)
    }

    fn done(refs: Vec<u32>) -> Item {
        Item {
            id: "i0".into(),
            text: "row".into(),
            state: State::Done,
            kind: crate::model::Kind::Checkbox,
            file: "ROADMAP.md".into(),
            line: 1,
            section: String::new(),
            refs,
            tag: None,
            hash: String::new(),
            row_id: None,
            full_text: None,
            depends: None,
            bare: None,
            source: Default::default(),
            done_when: None,
        }
    }

    fn fake(endpoint: &str) -> Result<String, String> {
        assert!(endpoint.starts_with("repos/example/repo/"), "{endpoint}");
        let pull = |n: u32, state: &str, merged: Option<&str>, branch: &str, body: &str| {
            json!({ "number": n, "state": state, "merged_at": merged, "title": format!("title {n}"), "body": body,
                    "html_url": format!("https://github.com/example/repo/pull/{n}"), "head": { "ref": branch },
                    "user": { "login": "someone", "type": "User" }, "merge_commit_sha": "m1" })
        };
        let commit = |sha: &str, message: String| {
            json!({ "sha": sha, "author": { "login": "someone", "type": "User" }, "committer": null,
                    "commit": { "message": message, "author": { "email": "a@example.invalid", "date": "2026-01-01T00:00:00Z" }, "committer": {} } })
        };
        let v = if endpoint.contains("/issues?") {
            json!([{ "number": 3, "pull_request": {}, "performed_via_github_app": { "slug": "cursor" } }])
        } else if endpoint.contains("/pulls?") {
            json!([
                pull(1, "closed", Some("2026-01-01T02:00:00Z"), "work", ""),
                pull(2, "closed", None, "claude/x", ""),
                pull(3, "open", None, "plain", ""),
                pull(
                    4,
                    "open",
                    None,
                    "other",
                    "It mentions Generated with Claude Code in passing."
                ),
            ])
        } else if endpoint.contains("/pulls/1/") {
            json!([
                commit("a1", format!("work\n\n{CLAUDE}")),
                commit("a2", "more".into())
            ])
        } else {
            json!([])
        };
        Ok(v.to_string())
    }

    #[test]
    fn the_median_of_nothing_is_none() {
        assert_eq!(median(&mut []), None);
        assert_eq!(median(&mut [7]), Some(7));
        assert_eq!(median(&mut [9, 1, 5]), Some(5));
        assert_eq!(median(&mut [9, 1, 5, 3]), Some(4));
    }

    #[test]
    fn commits_roll_up_into_their_pull_request_and_agents_are_counted() {
        let (_t, mut p) = repo();
        p.items = vec![done(vec![1]), done(vec![2])];
        let a = read_with(&p, None, None, &fake, None);
        assert_eq!(a.github, "ok");
        let claude = a.agents.iter().find(|x| x.agent == Agent::Claude).unwrap();
        assert_eq!(
            (claude.role, claude.confidence),
            (Role::Authored, Confidence::High),
            "the commit trailer is stronger than the claude/ branch"
        );
        assert_eq!(
            (
                claude.pulls_opened,
                claude.pulls_merged,
                claude.pulls_abandoned
            ),
            (2, 1, 1),
            "#1 by its commit, #2 by its branch"
        );
        assert_eq!(claude.lead_time_secs, Some(7200));
        assert_eq!(
            claude.items_delivered, 1,
            "only the merged pull request delivers"
        );
        assert_eq!(claude.commits, 2, "one in #1 and one local");
        let cursor = a.agents.iter().find(|x| x.agent == Agent::Cursor).unwrap();
        assert_eq!((cursor.pulls_open, cursor.branches), (1, 1));
        assert_eq!(
            a.unknown.pulls, 1,
            "a mention of the footer is not the footer"
        );
        assert_eq!(a.unknown.branches, 1, "feature");
        assert_eq!(a.unknown.commits, 2, "a2 and the hand-made local commit");
        assert_eq!(a.pulls[0].commits, 2);
    }

    #[test]
    fn a_failed_read_keeps_the_local_signals_and_says_so() {
        let (_t, p) = repo();
        let a = read_with(&p, None, None, &|_| Err("HTTP 404".into()), None);
        assert_eq!(a.github, "error: HTTP 404");
        assert!(!a.complete());
        assert!(a
            .agents
            .iter()
            .any(|x| x.agent == Agent::Claude && x.commits == 1));
        assert!(a
            .agents
            .iter()
            .any(|x| x.agent == Agent::Cursor && x.branches == 1));
        // past the deadline the list is kept and the commits are not asked for
        let late = read_with(&p, None, Some(Instant::now()), &fake, None);
        assert_eq!(late.github, "partial");
        assert!(late.pulls.iter().all(|x| !x.commits_read));
    }

    #[test]
    fn gh_is_not_asked_when_off_or_without_a_folder() {
        let (_t, mut p) = repo();
        let never = |_: &str| -> Result<String, String> { panic!("gh was asked") };
        assert_eq!(read_with(&p, Some("off"), None, &never, None).github, "off");
        p.remote_only = true;
        let a = read_with(&p, Some("remote-only"), None, &never, None);
        assert!(a.agents.is_empty() && a.unknown == Unknown::default());
    }

    fn merged_pull(number: u32, merge_sha: &str, whole: bool, commits: &[Value]) -> RawPull {
        let v = json!({ "number": number, "state": "closed", "merged_at": "2026-01-02T00:00:00Z",
                        "merge_commit_sha": merge_sha, "head": { "ref": "work" } });
        let mut p = raw_pull(&v, &HashMap::new()).unwrap();
        p.commits = commits.iter().filter_map(pull_commit).collect();
        p.record.commits_read = !commits.is_empty();
        p.whole = whole;
        p
    }

    fn api_commit(sha: &str, message: &str) -> Value {
        json!({ "sha": sha, "commit": { "message": message,
                "author": { "email": "t@example.invalid", "date": "2026-01-01T00:00:00Z" } } })
    }

    fn on_main(sha: &str, message: &str) -> CommitRecord {
        let time = parse_iso("2026-01-01T00:00:00Z");
        CommitRecord {
            sha: sha.into(),
            time,
            work: work(Some("t@example.invalid"), time, message),
            found: classify(Kind::Commit, &commit_signals(message)),
        }
    }

    fn roll(pulls: Vec<RawPull>, commits: Vec<CommitRecord>) -> (u32, u32) {
        let a = assemble(&[], "ok".into(), false, pulls, commits, vec![]);
        let claude = a.agents.iter().find(|x| x.agent == Agent::Claude);
        (claude.map_or(0, |x| x.commits), a.unknown.commits)
    }

    #[test]
    fn rebased_copies_are_counted_once() {
        let helped = format!("helped\n\n{CLAUDE}");
        let pull = merged_pull(
            1,
            "new2",
            true,
            &[api_commit("old1", &helped), api_commit("old2", "more")],
        );
        // the API gives no trailing newline, git does
        let main = vec![
            on_main("new2", "more\n"),
            on_main("new1", &format!("{helped}\n")),
            on_main("x", "something else"),
        ];
        assert_eq!(roll(vec![pull], main), (1, 2));
        // two copies on local branches alone
        assert_eq!(
            roll(vec![], vec![on_main("a", &helped), on_main("b", &helped)]),
            (1, 0)
        );
    }

    #[test]
    fn a_squash_commit_counts_while_the_pull_requests_commits_are_not_all_read() {
        let squashed = || vec![on_main("m1", &format!("squashed\n\n{CLAUDE}"))];
        assert_eq!(
            roll(vec![merged_pull(1, "m1", false, &[])], squashed()),
            (1, 0)
        );
        let first_page = [api_commit("a1", "work")];
        assert_eq!(
            roll(vec![merged_pull(1, "m1", false, &first_page)], squashed()),
            (1, 1)
        );
        assert_eq!(
            roll(vec![merged_pull(1, "m1", true, &first_page)], squashed()),
            (0, 1)
        );
    }

    fn numbered(range: std::ops::RangeInclusive<u32>) -> String {
        let pulls: Vec<Value> = range
            .map(|n| json!({ "number": n, "state": "open", "head": { "ref": "b" } }))
            .collect();
        Value::from(pulls).to_string()
    }

    #[test]
    fn the_deadline_leaves_out_the_oldest_pull_requests() {
        let fetch = |ep: &str| {
            if ep.contains("/pulls?") {
                return Ok(numbered(1..=10));
            }
            if ep.contains("/commits") {
                std::thread::sleep(std::time::Duration::from_millis(1500));
            }
            Ok("[]".to_string())
        };
        let deadline = Instant::now() + std::time::Duration::from_millis(1000);
        let (pulls, complete, _) = github_pulls(&fetch, "o/r", Some(deadline), None).unwrap();
        let read: Vec<u32> = pulls
            .iter()
            .filter(|p| p.record.commits_read)
            .map(|p| p.record.number)
            .collect();
        assert_eq!((read, complete), (vec![1, 2, 3, 4], false));
    }

    #[test]
    fn a_cut_pull_request_list_says_from_when_merges_are_complete() {
        let (_t, p) = repo();
        let listed = |count: usize| {
            move |endpoint: &str| -> Result<String, String> {
                let rows: Vec<Value> = if endpoint.contains("/pulls?") {
                    (1..=count)
                        .map(|n| {
                            json!({ "number": n, "state": "closed", "head": { "ref": "w" },
                                    "updated_at": format!("1970-01-01T00:{:02}:00Z", 59 - n) })
                        })
                        .collect()
                } else {
                    vec![]
                };
                Ok(Value::Array(rows).to_string())
            }
        };
        let cut = read_with(&p, None, None, &listed(MAX_PULLS), None);
        assert_eq!(cut.pulls_since, Some((59 - MAX_PULLS as i64) * 60));
        assert_eq!(
            read_with(&p, None, None, &listed(2), None).pulls_since,
            None
        );
    }

    #[test]
    fn nothing_more_is_asked_past_the_deadline() {
        let fetch = |ep: &str| {
            assert!(ep.contains("/pulls?"), "asked {ep}");
            Ok(numbered(1..=2))
        };
        let (_, complete, _) = github_pulls(&fetch, "o/r", Some(Instant::now()), None).unwrap();
        assert!(!complete);
        assert_eq!(call_secs(None), TIMEOUT_SECS);
        assert_eq!(call_secs(Some(Instant::now())), 1);
        let soon = Instant::now() + std::time::Duration::from_secs(5);
        assert!((4..=5).contains(&call_secs(Some(soon))));
    }

    #[test]
    fn the_issue_list_is_paged_until_every_pull_request_is_seen() {
        let page = |with: Option<u32>| {
            let mut rows = vec![json!({ "number": 900 }); ISSUES_PER_PAGE];
            if let Some(n) = with {
                rows[0] = json!({ "number": n, "pull_request": {}, "performed_via_github_app": { "slug": "cursor" } });
            }
            Ok(Value::from(rows).to_string())
        };
        let fetch = |ep: &str| match ep {
            e if e.contains("/pulls?") => Ok(numbered(1..=1)),
            e if e.ends_with("&page=1") => page(None),
            e if e.ends_with("&page=2") => page(Some(1)),
            e if e.contains("/issues?") => panic!("asked {e}"),
            _ => Ok("[]".into()),
        };
        let (pulls, complete, limited) = github_pulls(&fetch, "o/r", None, None).unwrap();
        assert_eq!(pulls[0].signals.app_slug.as_deref(), Some("cursor"));
        assert!(complete && !limited);
        // never found: stop at the cap and say the read was limited
        let never = |ep: &str| match ep {
            e if e.contains("/pulls?") => Ok(numbered(1..=1)),
            e if e.contains("/issues?") => page(None),
            _ => Ok("[]".into()),
        };
        let (_, complete, limited) = github_pulls(&never, "o/r", None, None).unwrap();
        assert!(complete && limited);
    }

    #[test]
    fn trailers_footers_and_dates_are_read() {
        let t = trailers("subject\n\nbody: text\n\nCo-Authored-By: Claude <noreply@anthropic.com>\nClaude-Session: https://claude.ai/code/session_x\n");
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].email.as_deref(), Some("noreply@anthropic.com"));
        assert!(trailers("fix: a subject only").is_empty());
        let s =
            commit_signals("x\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)");
        assert!(s.has_generated_footer);
        assert_eq!(parse_iso("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_iso("2026-03-01T00:00:01Z"), Some(1_772_323_201));
        assert_eq!(parse_iso("yesterday"), None);
    }

    #[test]
    fn whole_commit_lists_are_saved_under_head_and_base_and_nothing_else_is() {
        let data = tempfile::tempdir().unwrap();
        let asked = std::cell::Cell::new(0);
        let count = std::sync::atomic::AtomicUsize::new(0);
        // the head each pull request is listed with, and whether its commits can be read
        let run = |head: &str, ok: bool, fresh: bool| {
            let fetch = |ep: &str| {
                if ep.contains("/pulls?") {
                    Ok(
                        json!([{ "number": 1, "state": "open", "head": { "ref": "b", "sha": head },
                        "base": { "sha": "base" } }])
                        .to_string(),
                    )
                } else if ep.contains("/issues?") {
                    Ok("[]".into())
                } else {
                    count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let commit = json!([{ "sha": "tip", "commit": { "message": CLAUDE,
                        "author": { "email": "t@example.invalid", "date": "2026-01-02T03:04:05Z" } } }]);
                    ok.then(|| commit.to_string()).ok_or("HTTP 500".into())
                }
            };
            let store = Store {
                data_dir: data.path(),
                fresh,
            };
            let saved = store.open("o/r");
            let (pulls, ..) = github_pulls(&fetch, "o/r", None, Some(&saved)).unwrap();
            saved.save();
            asked.set(count.load(std::sync::atomic::Ordering::SeqCst));
            pulls[0].commits.len()
        };
        // a failure, and an answer that does not end at the listed head, are asked again
        assert_eq!(run("tip", false, false), 0);
        assert_eq!(run("moved", true, false), 1);
        assert_eq!(run("moved", true, false), 1);
        assert_eq!(asked.get(), 3);
        // a whole answer is not
        assert_eq!(run("tip", true, false), 1);
        assert_eq!(run("tip", false, false), 1);
        assert_eq!(asked.get(), 4);
        // until a fresh read is asked for
        assert_eq!(run("tip", true, true), 1);
        assert_eq!(asked.get(), 5);
        // no message or address is on disk
        let folder = data.path().join("github-answers");
        let file = std::fs::read_dir(folder).unwrap().next().unwrap().unwrap();
        let text = std::fs::read_to_string(file.path()).unwrap();
        assert!(!text.contains("example.invalid") && !text.contains("Co-Authored"));
    }
}
