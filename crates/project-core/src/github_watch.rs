//! What the watcher asks GitHub about one project: the facts a scan shows, and through [`crate::events`] the checks of the open
//! pull requests, the default branch, and what was merged into it a moment ago.
//!
//! What was seen is kept between launches in `<app data>/github-watch/`, one JSON file per repository, so that an unchanged
//! answer stays free and a merge made while the app was closed is noticed. It holds the repository's name, numbers, times,
//! commit ids and answer tags: no titles, branch names or people.

use crate::events::{
    graphql_low, poll_while, CheckState, FeedState, MergedPull, Options, PollStatus,
};
use crate::scan::{origin_repo, read_github_while, GithubFacts};
use crate::{record, settings};
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const VERSION: u32 = 1;
const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_REPOS: usize = 200;
/// Of GitHub's hourly limit, what is left to the pages the owner opens and to everything else that uses the sign-in.
const KEEP_FREE_PERCENT: u64 = 20;
/// The wait when a query that does not say how long is refused for the limit.
const REFUSED_SECS: u64 = 600;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PullChecks {
    pub number: u64,
    pub head: String,
    pub checks: CheckState,
}

/// The part that changes without the project changing. A pull request that is not in `pulls` was not read: its checks are not
/// known.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Look {
    pub branch_head: Option<String>,
    pub branch: CheckState,
    pub pulls: Vec<PullChecks>,
    /// Merged into the default branch, which is not known to be green with them yet.
    pub merged: Vec<MergedPull>,
    /// Every list and check was read. Without it something above may be missing or old.
    #[serde(default)]
    pub whole: bool,
}

impl Look {
    fn of(feed: &FeedState, whole: bool) -> Self {
        let branch = feed.branch();
        Look {
            branch_head: branch.head,
            branch: branch.checks,
            pulls: feed
                .pulls()
                .into_iter()
                .map(|(number, head, checks)| PullChecks {
                    number,
                    head,
                    checks,
                })
                .collect(),
            merged: feed.merged().to_vec(),
            whole,
        }
    }

    /// A merge waits for the default branch, and its result can come any minute.
    pub fn settling(&self) -> bool {
        !self.merged.is_empty() && self.branch != CheckState::Failed
    }
}

#[derive(Default)]
pub struct Answer {
    pub facts: GithubFacts,
    /// `None` when `origin` is not on GitHub.
    pub look: Option<Look>,
    pub feed: Option<FeedState>,
    /// GitHub asked to wait, or little of the hourly limit is left: seconds since 1970.
    pub wait_until: Option<u64>,
    /// Checks or the default branch could not be read, for another reason than that.
    pub failed: bool,
}

/// One question.
pub struct Ask<'a> {
    pub root: &'a Path,
    /// What the last answer gave back.
    pub feed: Option<FeedState>,
    pub data_dir: Option<&'a Path>,
    /// Seconds since 1970.
    pub now: u64,
    /// Asked before every query; nothing more is asked once it says no.
    pub go: &'a (dyn Fn() -> bool + Sync),
}

/// The facts and the checks are asked for at the same time, so that neither waits for the other.
pub fn ask(q: Ask) -> Answer {
    let repo = origin_repo(q.root);
    let (root, go, now) = (q.root, q.go, q.now);
    let (facts, mut answer) = std::thread::scope(|s| {
        let facts = s.spawn(move || read_github_while(root, go));
        let answer = checks(q, repo.as_deref(), &Options::default());
        (facts.join(), answer)
    });
    match facts {
        Ok(facts) => answer.facts = facts,
        // as a failure in this thread would
        Err(e) => std::panic::resume_unwind(e),
    }
    settle(&mut answer, repo.as_deref(), now);
    answer
}

/// Join what the facts say with the checks.
fn settle(a: &mut Answer, repo: Option<&str>, now: u64) {
    if a.facts.repo.as_deref() != repo {
        // `origin` was changed in between
        a.look = None;
    }
    let refused = a
        .facts
        .problem()
        .is_some_and(|p| p.to_ascii_lowercase().contains("rate limit"));
    if refused {
        a.wait_until = a.wait_until.max(Some(now + REFUSED_SECS));
    }
}

fn checks(q: Ask, repo: Option<&str>, opts: &Options) -> Answer {
    let mut answer = Answer {
        feed: q.feed,
        ..Default::default()
    };
    let Some(repo) = repo else {
        return answer;
    };
    let mut feed = answer
        .feed
        .take()
        .filter(|f| f.repo().eq_ignore_ascii_case(repo))
        .or_else(|| q.data_dir.map(|d| load(d, repo)))
        .unwrap_or_default();
    // the caller decides when to ask, and waits for all repositories when GitHub says so
    feed.due_now();
    let before = kept(&feed);
    let opts = Options {
        budget_secs: 45,
        keep_free_percent: KEEP_FREE_PERCENT,
        ..opts.clone()
    };
    let Ok(poll) = poll_while(repo, &mut feed, q.now, &opts, q.go) else {
        return answer;
    };
    answer.failed = poll.failed;
    answer.wait_until = match poll.status {
        PollStatus::RateLimited => Some(poll.next_poll_at),
        _ => graphql_low(&opts, q.now, q.go),
    };
    answer.look = Some(Look::of(&feed, poll.complete));
    if let Some(data) = q.data_dir.filter(|_| (q.go)()) {
        if before != kept(&feed) {
            save(data, repo, &feed);
        }
    }
    answer.feed = Some(feed);
    answer
}

#[derive(Serialize)]
struct Contents<'a> {
    v: u32,
    feed: &'a FeedState,
}

#[derive(Deserialize)]
struct Stored {
    v: u32,
    feed: FeedState,
}

/// The file's text for this state. The time of the next look is not in it, so that a look without news writes nothing.
fn kept(feed: &FeedState) -> Vec<u8> {
    let mut feed = feed.clone();
    feed.due_now();
    serde_json::to_vec(&Contents {
        v: VERSION,
        feed: &feed,
    })
    .unwrap_or_default()
}

fn file(data_dir: &Path, repo: &str) -> PathBuf {
    data_dir
        .join("github-watch")
        .join(record::record_name(&repo.to_ascii_lowercase()))
        .with_extension("json")
}

/// A file that is missing, damaged, a link, too large or about another repository reads as nothing seen yet.
fn load(data_dir: &Path, repo: &str) -> FeedState {
    let path = file(data_dir, repo);
    let read = || -> Option<FeedState> {
        record::refuse_link(path.parent()?).ok()?;
        let mut bytes = Vec::new();
        record::open(&path, OpenOptions::new().read(true))
            .ok()?
            .take(MAX_FILE_BYTES + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return None;
        }
        let c: Stored = serde_json::from_slice(&bytes).ok()?;
        (c.v == VERSION && c.feed.repo().eq_ignore_ascii_case(repo)).then_some(c.feed)
    };
    read().unwrap_or_default()
}

/// A failure is not reported: the next launch only asks for everything again.
fn save(data_dir: &Path, repo: &str, feed: &FeedState) {
    let path = file(data_dir, repo);
    let bytes = kept(feed);
    if bytes.is_empty() || bytes.len() as u64 > MAX_FILE_BYTES {
        return;
    }
    if !path.exists() {
        make_room(path.parent());
    }
    let _ = settings::replace_file(&path, &bytes);
}

/// Repositories that are watched no longer leave their files behind: the longest unused go first.
fn make_room(folder: Option<&Path>) {
    let mut files: Vec<(SystemTime, PathBuf)> = folder
        .filter(|f| record::refuse_link(f).is_ok())
        .and_then(|f| fs::read_dir(f).ok())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    files.sort();
    let extra = (files.len() + 1).saturating_sub(MAX_REPOS);
    for (_, path) in files.into_iter().take(extra) {
        let _ = fs::remove_file(path);
    }
}

#[cfg(all(test, unix))]
#[path = "github_watch_tests.rs"]
mod tests;
