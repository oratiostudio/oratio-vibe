//! What reached the default branch, newest first: one row per merged pull request or per direct commit, with what
//! GitHub says about its checks and reviews, the work items it cites and the risk flags of its changed files (the
//! Landed tab, version 1). Read only when that tab is opened.
//!
//! Read-only like the rest of the crate: `git` queries, one `gh api graphql` **query** per page and, for file flags, a
//! bounded number of `gh api --method GET` calls. Every argument is fixed or validated (`owner/name`, a commit id, a
//! number) and goes in as an argv array; repository data is never built into the query. Nothing is fetched.
//! Pull request bodies and commit messages are read to match work items and agent signals, then dropped, and no
//! account name is returned.
//!
//! **Unknown is its own answer.** Anything that could not be read is `unknown` or `notChecked`, never a pass and never
//! a fault. Titles, branch names, item text and file paths are repository text: the window masks them for a repository
//! that is not public. Nothing here goes into MCP or command-line output. The window saves what was seen in the app's own
//! record ([`crate::record`]), whose export is the one file it can leave in.

use crate::activity::{commit_signals, parse_iso, text_flags};
use crate::agents::{
    classify, models, roll_up, Account, Attribution, Kind as Record, Signals, Trailer,
};
use crate::git::{self, find_bin, run_capture};
use crate::launches::run_ids;
use crate::manifest::Visibility;
use crate::model::{Item, Kind, Project, State};
use crate::parse::pr_refs;
use crate::pull_view::{file_flags, shown, Flag};
use crate::remote::split_repo;
use crate::saved::{Saved, Store};
use crate::visibility::{github_repo, parse_visibility};
use regex::Regex;
use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Commits asked for in one GraphQL page. With merge commits, fewer changes than this come out of one page.
pub const PAGE_COMMITS: usize = 60;
/// Commits listed from git alone in one page.
pub const LOCAL_COMMITS: usize = 60;
/// Newest rows whose changed files are read with the list; the rest are read when asked for.
pub const EAGER_FILES: usize = 12;
const WORKERS: usize = 4;
const QUERY_SECS: u64 = 25;
const FILES_SECS: u64 = 12;
/// No file read is started this long after the page was asked for.
const BUDGET: Duration = Duration::from_secs(45);
const MAX_QUERY_BYTES: u64 = 8 * 1024 * 1024;
const MAX_FILES_BYTES: u64 = 4 * 1024 * 1024;
const FILES_PAGE: usize = 100;
const MAX_FLAGS: usize = 20;
const MAX_LINKS: usize = 8;
const MAX_TEXT_BYTES: usize = 16 * 1024;
const LOG_SECS: u64 = 20;
/// Failed commits whose conclusions are read, per page.
const MAX_CONFIRMS: usize = 20;
/// Checks read for one of them. With more, it stays failed.
const MAX_CONTEXTS_BYTES: u64 = 1024 * 1024;

const QUERY: &str = "query($owner: String!, $name: String!, $at: String!, $first: Int!) {
  rateLimit { resetAt }
  repository(owner: $owner, name: $name) {
    nameWithOwner
    visibility
    defaultBranchRef { name }
    object(expression: $at) {
      ... on Commit {
        oid
        history(first: $first) {
          nodes {
            oid
            messageHeadline
            message
            committedDate
            parents(first: 1) { nodes { oid } }
            author { email user { login } }
            committer { email }
            statusCheckRollup { state }
            associatedPullRequests(first: 3) {
              totalCount
              nodes {
                number
                title
                body
                merged
                mergedAt
                baseRefName
                headRefName
                headRefOid
                baseRepository { nameWithOwner }
                mergeCommit { oid }
                author { __typename login }
                mergedBy { login }
                tip: commits(last: 1) { nodes { commit { oid statusCheckRollup { state } } } }
                recent: commits(last: 10) { totalCount nodes { commit { message author { email } committer { email } } } }
                reviews(last: 30) { totalCount nodes { state submittedAt commit { oid } author { __typename login } } }
              }
            }
          }
        }
      }
    }
  }
}";

/// The conclusions behind one commit's failed rollup.
const CHECKS_QUERY: &str = "query($owner: String!, $name: String!, $oid: GitObjectID!) {
  repository(owner: $owner, name: $name) {
    object(oid: $oid) {
      ... on Commit {
        statusCheckRollup {
          contexts(first: 100) {
            totalCount
            nodes { __typename ... on CheckRun { status conclusion } ... on StatusContext { state } }
          }
        }
      }
    }
  }
}";

/// How the change reached the default branch.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct How {
    /// `pull` (a merged pull request into the default branch), `direct` (no merged pull request), `otherBranch` (a
    /// pull request merged into another branch, which then reached the default branch without one) or `unknown`.
    pub kind: &'static str,
    pub number: Option<u32>,
    /// The other branch, for `otherBranch`. Repository text.
    pub base: Option<String>,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    /// Reviews by people other than whoever opened it: `approved`, `changesRequested`, `commented`, `none` or
    /// `unknown`.
    pub people: &'static str,
    /// The same for bot and agent accounts. A bot's approval is not a person's.
    pub bots: &'static str,
    /// `people` is `approved`, and every approval that stands was given to a commit before the one that was merged.
    pub people_earlier: bool,
    /// The same for `bots`.
    pub bots_earlier: bool,
}

/// A scanned work item the change cites.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Linked {
    pub item_id: String,
    pub row_id: Option<String>,
    /// Repository text.
    pub text: String,
    pub state: State,
    /// `id` (the change names the item's id) or `pull` (the item cites the pull request).
    pub by: &'static str,
    /// The hash of the row's text, for the record.
    #[serde(skip)]
    pub hash: String,
}

/// The risk flags of a change's files.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Files {
    /// `checked` (every file read), `partial` (some not read) or `notChecked`.
    pub state: &'static str,
    pub flags: Vec<Flag>,
    pub note: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    /// The newest commit of the change.
    pub sha: String,
    pub url: Option<String>,
    /// Repository text.
    pub title: String,
    /// Seconds since the Unix epoch: the merge, or the commit.
    pub when: Option<i64>,
    /// Commits of this change on the default branch.
    pub commits: u32,
    pub how: How,
    /// Empty means unknown, never "a person".
    pub agents: Vec<Attribution>,
    /// The models that the commits name themselves.
    pub models: Vec<String>,
    /// `dependabot`, `renovate` or `other` when a bot opened the pull request.
    pub bot: Option<&'static str>,
    /// Who merged against who opened: `same`, `another`, `unknown`, or `notApplicable` without a pull request.
    pub merged_by: &'static str,
    /// `passed`, `failed`, `cancelled` (nothing failed, but a check was cancelled or went stale: never a pass),
    /// `pending`, `none` (no check ran) or `unknown`. For a pull request, at the head that was merged.
    pub checks: &'static str,
    /// A check failed on the commit a pull request put on the default branch, though not on the pull request.
    pub failed_after_merge: bool,
    /// Checks on that commit were only cancelled or stale. A fact, not a fault: the pull request's checks speak for it.
    pub cancelled_after_merge: bool,
    pub review: Review,
    pub items: Vec<Linked>,
    pub files: Files,
    /// What to look at: `straight`, `checksFailed`, `checksCancelled`, `failedAfterMerge`, `noChecks`, `riskyFiles`.
    pub attention: Vec<&'static str>,
    /// Every commit of the change.
    #[serde(skip)]
    pub(crate) shas: Vec<String>,
    /// The sessions of the app that its description names ([`crate::launches`]). Anyone can type them.
    #[serde(skip)]
    pub(crate) runs: Vec<String>,
    /// The commit `checks` was read at.
    #[serde(skip)]
    pub(crate) checked_at: String,
    /// The checks of the commit a pull request put on the default branch.
    #[serde(skip)]
    pub(crate) merged_checks: &'static str,
    /// Whether `failed_after_merge` could be told.
    #[serde(skip)]
    pub(crate) after_known: bool,
    /// A failure whose conclusions were not all read, so it may only have been cancelled.
    #[serde(skip)]
    pub(crate) unconfirmed: bool,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Landed {
    /// `ok`, `partial`, `off`, `noRemote`, `noGh`, `notSignedIn`, `rateLimited` or `unreadable`.
    pub github: &'static str,
    /// Why something is missing or short. Fixed words, never repository text.
    pub notes: Vec<&'static str>,
    /// Repository text.
    pub default_branch: Option<String>,
    pub visibility: Visibility,
    /// Newest first.
    pub rows: Vec<Row>,
    /// Pass as `from` to read the next, older page. `None` when there is nothing older to read.
    pub older: Option<String>,
    /// There are work items to match against. When false, no row is "without a linked item".
    pub items_checked: bool,
    /// A time GitHub's answer cannot be later than: the end of its rate limit window. The record does not take this
    /// computer's clock beyond it.
    #[serde(skip)]
    pub(crate) answered_by: Option<i64>,
    /// Set by the window after saving the page to the record.
    pub record: Option<crate::record::Status>,
}

/// What one `gh` run printed.
pub(crate) struct Answer {
    pub(crate) success: bool,
    pub(crate) stdout: String,
    pub(crate) stderr: String,
    pub(crate) truncated: bool,
}

/// Runs `gh`: arguments, a time limit in seconds and the most bytes of output to keep.
pub(crate) type Gh<'a> = dyn Fn(&[&str], u64, u64) -> Option<Answer> + Sync + 'a;

pub(crate) fn run_gh(bin: &Path, args: &[&str], secs: u64, max: u64) -> Option<Answer> {
    let c = run_capture(bin, &std::env::temp_dir(), args, secs, max).ok()?;
    Some(Answer {
        success: c.success,
        stdout: c.stdout,
        stderr: c.stderr,
        truncated: c.truncated,
    })
}

/// A full commit id, the only form that is passed on to `git` or `gh`.
pub(crate) fn valid_oid(s: &str) -> bool {
    (s.len() == 40 || s.len() == 64) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The newest changes on the default branch, or the next older page from `from`.
///
/// `gh` is started only when `use_gh` is on and the repository is on github.com. The history, checks and reviews are
/// always read now; `store` only spares asking again for the files of a merged change.
pub fn read(
    project: &Project,
    use_gh: bool,
    from: Option<&str>,
    store: Option<Store>,
) -> Result<Landed, String> {
    let bin = if use_gh { find_bin("gh") } else { None };
    let gh = bin
        .as_ref()
        .map(|b| move |a: &[&str], s: u64, m: u64| run_gh(b, a, s, m));
    read_with(project, use_gh, from, gh.as_ref().map(|f| f as &Gh), store)
}

/// [`read`] by itself, with GitHub: `go` is asked before every query, and once it says no nothing more is asked.
pub(crate) fn read_while(
    project: &Project,
    from: Option<&str>,
    store: Store,
    go: &(dyn Fn() -> bool + Sync),
) -> Result<Landed, String> {
    let bin = find_bin("gh");
    let gh = bin
        .as_ref()
        .map(|b| move |a: &[&str], s: u64, m: u64| if go() { run_gh(b, a, s, m) } else { None });
    let gh = gh.as_ref().map(|f| f as &Gh);
    read_with(project, true, from, gh, Some(store))
}

/// `owner/name` on github.com: from the checkout's `origin`, or the address of a repository read remotely.
pub(crate) fn slug_of(project: &Project) -> Option<String> {
    let url = if project.remote_only {
        project.remote.clone()?
    } else {
        git::run(Path::new(&project.path), &["remote", "get-url", "origin"]).ok()?
    };
    github_repo(&url).filter(|s| split_repo(s).is_some())
}

fn read_with(
    project: &Project,
    use_gh: bool,
    from: Option<&str>,
    gh: Option<&Gh>,
    store: Option<Store>,
) -> Result<Landed, String> {
    if from.is_some_and(|f| !valid_oid(f)) {
        return Err("that is not a commit id".into());
    }
    let started = Instant::now();
    let items = candidates(project);
    let why = match (slug_of(project), use_gh, gh) {
        (None, _, _) => "noRemote",
        (_, false, _) => "off",
        (_, _, None) => "noGh",
        (Some(slug), true, Some(gh)) => match query(gh, &slug, from) {
            Ok(data) => {
                let mut page = assemble(&data, &slug, &items);
                let name = current_name(&data, &slug);
                let saved = store.map(|s| s.open(name));
                add_files(&mut page.rows, gh, name, started, saved.as_ref());
                if let Some(s) = &saved {
                    s.save();
                }
                confirm_failures(&mut page.rows, gh, name, started);
                page.rows.iter_mut().for_each(flag_attention);
                return Ok(page);
            }
            Err(why) => why,
        },
    };
    if project.remote_only {
        return Ok(Landed {
            github: why,
            notes: vec![reason(why)],
            default_branch: None,
            visibility: project.remote_visibility,
            rows: vec![],
            older: None,
            items_checked: !items.is_empty(),
            answered_by: None,
            record: None,
        });
    }
    Ok(local(Path::new(&project.path), why, from, &items))
}

pub(crate) fn reason(why: &str) -> &'static str {
    match why {
        "noRemote" => "Not checked: no GitHub remote",
        "off" => "Not checked: GitHub lookups are off",
        "noGh" => "Not checked: the gh command was not found",
        "notSignedIn" => "Not checked: gh is not signed in to GitHub",
        "rateLimited" => "Not checked: GitHub's rate limit was reached",
        _ => "Not checked: GitHub could not be read",
    }
}

/// One page of history. `Err` is the status that says why there is none.
fn query(gh: &Gh, slug: &str, from: Option<&str>) -> Result<Value, &'static str> {
    let (owner, name) = split_repo(slug).ok_or("unreadable")?;
    let query = format!("query={QUERY}");
    let owner = format!("owner={owner}");
    let name = format!("name={name}");
    let at = format!("at={}", from.unwrap_or("HEAD"));
    let first = format!("first={PAGE_COMMITS}");
    // `-f` sends a string as it is; `-F` only for the fixed number
    let args = [
        "api",
        "graphql",
        "--hostname",
        "github.com",
        "-f",
        &query,
        "-f",
        &owner,
        "-f",
        &name,
        "-f",
        &at,
        "-F",
        &first,
    ];
    let answer = gh(&args, QUERY_SECS, MAX_QUERY_BYTES).ok_or("unreadable")?;
    if answer.truncated {
        return Err("unreadable");
    }
    let body: Value = serde_json::from_str(&answer.stdout).unwrap_or(Value::Null);
    if body["data"]["repository"].is_object() {
        return Ok(body);
    }
    Err(why_failed(&answer, &body))
}

/// GitHub's error messages, and gh's copy of them, can name the repository, so a list of errors is told apart by its
/// `type` alone. Without one, only gh's own words are searched.
pub(crate) fn why_failed(answer: &Answer, body: &Value) -> &'static str {
    if let Some(errors) = body["errors"].as_array().filter(|e| !e.is_empty()) {
        return if errors.iter().any(|e| e["type"] == "RATE_LIMITED") {
            "rateLimited"
        } else {
            "unreadable"
        };
    }
    let said = answer.stderr.to_ascii_lowercase();
    let signed_out = ["gh auth login", "http 401", "bad credentials"];
    if said.contains("rate limit") {
        "rateLimited"
    } else if !answer.success && signed_out.iter().any(|s| said.contains(s)) {
        "notSignedIn"
    } else {
        "unreadable"
    }
}

/// The repository's name now. GitHub follows a rename or transfer for the old name in `origin`, and answers with the
/// new one everywhere else.
fn current_name<'a>(body: &'a Value, slug: &'a str) -> &'a str {
    body["data"]["repository"]["nameWithOwner"]
        .as_str()
        .filter(|n| split_repo(n).is_some())
        .unwrap_or(slug)
}

fn str_of(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

fn nodes(v: &Value) -> &[Value] {
    v["nodes"].as_array().map_or(&[], Vec::as_slice)
}

fn capped(s: &str) -> &str {
    let mut end = s.len().min(MAX_TEXT_BYTES);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// The merged pull request a commit landed through, or how it landed without one.
fn landed_by<'a>(
    commit: &'a Value,
    slug: &str,
    default: &str,
    whole: bool,
) -> (How, Option<&'a Value>) {
    let how = |kind, number, base| How { kind, number, base };
    let unknown = (how("unknown", None, None), None);
    let list = &commit["associatedPullRequests"];
    let Some(all) = list["nodes"].as_array() else {
        return unknown;
    };
    let merged: Vec<&Value> = all
        .iter()
        .filter(|p| {
            p["merged"].as_bool() == Some(true)
                && str_of(&p["baseRepository"]["nameWithOwner"]).eq_ignore_ascii_case(slug)
        })
        .collect();
    let number = |p: &Value| p["number"].as_u64().and_then(|n| u32::try_from(n).ok());
    let into_default = merged
        .iter()
        .filter(|p| str_of(&p["baseRefName"]) == default)
        // the one whose merge made this commit, else the one that merged first
        .min_by_key(|p| {
            (
                p["mergeCommit"]["oid"] != commit["oid"],
                str_of(&p["mergedAt"]),
            )
        });
    if let Some(p) = into_default {
        return match number(p) {
            Some(n) => (how("pull", Some(n), None), Some(p)),
            None => unknown,
        };
    }
    // the one into the default branch may be among those left out, refused, or not answered
    let gap = all
        .iter()
        .any(|p| !p.is_object() || (p["merged"] == true && !p["baseRepository"].is_object()));
    if !whole || gap || list["totalCount"].as_u64().unwrap_or(0) > all.len() as u64 {
        return unknown;
    }
    match merged.first() {
        Some(p) => {
            let base = shown(str_of(&p["baseRefName"]));
            (how("otherBranch", number(p), Some(base)), Some(p))
        }
        None => (how("direct", None, None), None),
    }
}

/// Commits of the first-parent line that make one change.
struct Group<'a> {
    how: How,
    pull: Option<&'a Value>,
    commits: Vec<&'a Value>,
}

impl Group<'_> {
    /// The pull request's merge made the top commit, it has a single parent, and the pull request has more commits than
    /// are here: it was rebased (or squashed), and the rest of a rebase sits below.
    fn may_go_on(&self) -> bool {
        let top = self.commits[0];
        self.how.kind == "pull"
            && top["parents"]["nodes"].as_array().map_or(0, Vec::len) == 1
            && self.pull.is_some_and(|p| {
                p["mergeCommit"]["oid"] == top["oid"]
                    && (self.commits.len() as u64) < p["recent"]["totalCount"].as_u64().unwrap_or(0)
            })
    }

    /// GitHub does not always link every commit of a rebase merge to its pull request. A commit with no pull request,
    /// stamped at the same moment as the rebased commit above it, belongs to it, so that a rebase merge never reads as
    /// direct pushes.
    fn rebased_with(&self, commit: &Value) -> bool {
        let stamp = |c: &Value| parse_iso(str_of(&c["committedDate"]));
        self.may_go_on()
            && matches!((stamp(self.commits[0]), stamp(commit)), (Some(a), Some(b)) if a.abs_diff(b) <= 2)
    }
}

fn assemble(body: &Value, origin: &str, items: &[&Item]) -> Landed {
    let slug = current_name(body, origin);
    let repo = &body["data"]["repository"];
    let default = str_of(&repo["defaultBranchRef"]["name"]);
    // with errors in the answer, a missing value may be one that was refused, not one that is not there
    let whole = body["errors"].as_array().is_none_or(|e| e.is_empty());
    let history = nodes(&repo["object"]["history"]);
    let by_oid: HashMap<&str, &Value> = history.iter().map(|c| (str_of(&c["oid"]), c)).collect();

    let mut groups: Vec<Group> = Vec::new();
    let mut at = repo["object"]["oid"].as_str();
    let mut seen = HashSet::new();
    while let Some(commit) = at
        .filter(|o| seen.insert(*o))
        .and_then(|o| by_oid.get(o).copied())
    {
        at = commit["parents"]["nodes"][0]["oid"].as_str();
        let (how, pull) = landed_by(commit, slug, default, whole);
        // no pull request named at all: said to have none, or not said in a partial answer
        let bare = how.kind == "direct"
            || commit["associatedPullRequests"]["nodes"]
                .as_array()
                .is_some_and(Vec::is_empty);
        if let Some(last) = groups.last_mut() {
            if (how.kind == "pull" && last.how == how) || (bare && last.rebased_with(commit)) {
                last.commits.push(commit);
                continue;
            }
        }
        groups.push(Group {
            how,
            pull,
            commits: vec![commit],
        });
    }

    let mut older = at.filter(|o| valid_oid(o) && !by_oid.contains_key(o));
    // a rebased pull request can run over the end of the page: read it whole with the next one
    if older.is_some() && groups.len() > 1 && groups.last().is_some_and(Group::may_go_on) {
        older = groups.pop().and_then(|g| g.commits[0]["oid"].as_str());
    }

    let mut notes = Vec::new();
    if !whole {
        notes.push("GitHub could not answer everything; what is missing is marked unknown");
    }
    if default.is_empty() && whole {
        notes.push("No commits yet");
    } else if history.is_empty() {
        notes.push("The history could not be read");
    }
    Landed {
        github: if whole { "ok" } else { "partial" },
        notes,
        default_branch: Some(shown(default)).filter(|d| !d.is_empty()),
        visibility: parse_visibility(str_of(&repo["visibility"])),
        rows: groups
            .iter()
            .map(|g| row(g, [slug, origin], items, whole))
            .collect(),
        older: older.map(str::to_string),
        items_checked: !items.is_empty(),
        answered_by: parse_iso(str_of(&body["data"]["rateLimit"]["resetAt"])),
        record: None,
    }
}

/// A GraphQL actor in the REST form that [`crate::agents`] reads, where bot logins end in `[bot]`.
fn actor(v: &Value) -> Option<Account> {
    let login = v["login"].as_str()?;
    let bot = v["__typename"].as_str() == Some("Bot");
    Some(Account {
        login: Some(if bot && !login.eq_ignore_ascii_case("copilot") {
            format!("{login}[bot]")
        } else {
            login.to_string()
        }),
        account_type: if bot { "Bot" } else { "User" }.into(),
    })
}

fn bot_name(author: &Value) -> Option<&'static str> {
    if author["__typename"].as_str() != Some("Bot") {
        return None;
    }
    let login = str_of(&author["login"]).to_ascii_lowercase();
    Some(if login.starts_with("dependabot") {
        "dependabot"
    } else if login.starts_with("renovate") {
        "renovate"
    } else {
        "other"
    })
}

fn signals(commit: &Value) -> Signals {
    let mut s = commit_signals(capped(str_of(&commit["message"])));
    let email = |v: &Value| v["email"].as_str().map(str::to_string);
    s.author_email = email(&commit["author"]);
    s.committer_email = email(&commit["committer"]);
    s.author = actor(&commit["author"]["user"]);
    s
}

fn check_state(commit: &Value, whole: bool) -> &'static str {
    match commit["statusCheckRollup"]["state"].as_str() {
        Some("SUCCESS") => "passed",
        Some("FAILURE" | "ERROR") => "failed",
        Some(_) => "pending",
        // the field was answered with null: nothing ran
        None if whole && commit.get("statusCheckRollup").is_some_and(Value::is_null) => "none",
        None => "unknown",
    }
}

const UNKNOWN_REVIEW: Review = Review {
    people: "unknown",
    bots: "unknown",
    people_earlier: false,
    bots_earlier: false,
};

/// The reviews by people and by bots, not counting whoever opened the pull request.
fn reviews(pull: &Value, whole: bool) -> Review {
    let list = &pull["reviews"];
    let Some(all) = list["nodes"].as_array() else {
        return UNKNOWN_REVIEW;
    };
    let author = str_of(&pull["author"]["login"]);
    let merged_at = parse_iso(str_of(&pull["mergedAt"]));
    let mut untimed = false;
    // each reviewer's standing answer: a later comment does not take back an approval or a request for changes
    let mut latest: HashMap<(bool, &str), &'static str> = HashMap::new();
    // the commit each standing approval was given to
    let mut approved_at: HashMap<(bool, &str), &str> = HashMap::new();
    for r in all {
        let login = str_of(&r["author"]["login"]);
        if !login.is_empty() && login.eq_ignore_ascii_case(author) {
            continue;
        }
        let bot = r["author"]["__typename"].as_str() == Some("Bot")
            || ["claude", "cursoragent"]
                .iter()
                .any(|a| login.eq_ignore_ascii_case(a));
        let state = str_of(&r["state"]);
        let answer = match state {
            "APPROVED" => "approved",
            "CHANGES_REQUESTED" => "changesRequested",
            "COMMENTED" | "DISMISSED" => "commented",
            _ => continue,
        };
        // a review given after the merge did not let the change in
        match (parse_iso(str_of(&r["submittedAt"])), merged_at) {
            (Some(at), Some(merged)) if at <= merged => {}
            (Some(_), Some(_)) => continue,
            _ => {
                untimed = true;
                continue;
            }
        }
        let held = latest.entry((bot, login)).or_insert(answer);
        if state != "COMMENTED" {
            *held = answer;
        }
        if state == "APPROVED" {
            approved_at.insert((bot, login), str_of(&r["commit"]["oid"]));
        }
    }
    let cut = untimed || !whole || list["totalCount"].as_u64().unwrap_or(0) > all.len() as u64;
    let of = |bot: bool| {
        let has = |a: &str| latest.iter().any(|((b, _), v)| *b == bot && *v == a);
        if has("changesRequested") {
            "changesRequested"
        } else if has("approved") {
            "approved"
        } else if cut {
            "unknown"
        } else if has("commented") {
            "commented"
        } else {
            "none"
        }
    };
    let head = str_of(&pull["headRefOid"]);
    // Only when every approval's commit is known: otherwise one of them may be of what was merged. The query keeps
    // the newest reviews, so the ones it left out are of commits no later than these.
    let earlier = |bot: bool| {
        of(bot) == "approved"
            && !untimed
            && whole
            && !head.is_empty()
            && latest
                .iter()
                .filter(|((b, _), v)| *b == bot && **v == "approved")
                .all(|(who, _)| {
                    approved_at
                        .get(who)
                        .is_some_and(|oid| !oid.is_empty() && *oid != head)
                })
    };
    Review {
        people: of(false),
        bots: of(true),
        people_earlier: earlier(false),
        bots_earlier: earlier(true),
    }
}

/// The rows of the roadmap and other trackers that a change can cite.
fn candidates(project: &Project) -> Vec<&Item> {
    project
        .items
        .iter()
        .chain(project.tracked.iter().map(|t| &t.item))
        .filter(|i| matches!(i.kind, Kind::Checkbox | Kind::Table | Kind::Bullet))
        .collect()
}

/// `id` stands on its own in `text`: not part of a longer word or id.
pub(crate) fn names(text: &str, id: &str) -> bool {
    let part = |c: char| c.is_alphanumeric() || c == '-' || c == '_';
    !id.is_empty()
        && text.match_indices(id).any(|(at, _)| {
            !text[..at].chars().next_back().is_some_and(part)
                && !text[at + id.len()..].chars().next().is_some_and(part)
        })
}

/// The item cites `number` only as part of another repository, as in `other/repo#12`.
pub(crate) fn cites_elsewhere(item: &Item, own: &[&str], number: u32) -> bool {
    static QUALIFIED: OnceLock<Regex> = OnceLock::new();
    let qualified = QUALIFIED.get_or_init(|| {
        Regex::new(r"([A-Za-z0-9][A-Za-z0-9_.-]*/[A-Za-z0-9_.-]+)#(\d{1,6})\b")
            .expect("fixed pattern")
    });
    let text = item.full_text.as_deref().unwrap_or(&item.text);
    let mut elsewhere = false;
    let rest = qualified.replace_all(text, |c: &regex::Captures| {
        if own.iter().any(|o| o.eq_ignore_ascii_case(&c[1])) {
            return c[0].to_string();
        }
        elsewhere |= c[2].parse() == Ok(number);
        String::new()
    });
    elsewhere && !pr_refs(&rest).contains(&number)
}

fn links(items: &[&Item], texts: &[&str], number: Option<u32>, own: &[&str]) -> Vec<Linked> {
    let mut taken = HashSet::new();
    let mut out = Vec::new();
    for i in items {
        let by = if i
            .row_id
            .as_deref()
            .is_some_and(|id| texts.iter().any(|t| names(t, id)))
        {
            "id"
        } else if number.is_some_and(|n| i.refs.contains(&n) && !cites_elsewhere(i, own, n)) {
            "pull"
        } else {
            continue;
        };
        if taken.insert(i.row_id.as_deref().unwrap_or(&i.id)) {
            out.push(Linked {
                item_id: i.id.clone(),
                row_id: i.row_id.clone(),
                text: i.text.clone(),
                state: i.state,
                by,
                hash: i.hash.clone(),
            });
        }
        if out.len() >= MAX_LINKS {
            break;
        }
    }
    out
}

fn not_checked(note: &str) -> Files {
    Files {
        state: "notChecked",
        flags: vec![],
        note: Some(note.into()),
    }
}

/// A dependency bot's descriptions and commit bodies repeat other projects' release notes, where an id such as `C4`
/// means something else.
fn dependency_bot_email(email: &str) -> bool {
    email.contains("dependabot[bot]@") || email.contains("renovate[bot]@")
}

fn subject(message: &str) -> &str {
    message.lines().next().unwrap_or("")
}

/// `names` is the repository's name now, then the one in `origin`.
fn row(g: &Group, names: [&str; 2], items: &[&Item], whole: bool) -> Row {
    let slug = names[0];
    let top = g.commits[0];
    let sha = str_of(&top["oid"]).to_string();
    // only a pull request into the default branch speaks for the change
    let pull = g.pull.filter(|_| g.how.kind == "pull");
    let title = match pull {
        Some(p) => str_of(&p["title"]),
        None => str_of(&top["messageHeadline"]),
    };
    let when = pull
        .and_then(|p| parse_iso(str_of(&p["mergedAt"])))
        .or_else(|| parse_iso(str_of(&top["committedDate"])));

    let own: Vec<Signals> = g.commits.iter().map(|c| signals(c)).collect();
    let mut parts: Vec<_> = own.iter().map(|s| classify(Record::Commit, s)).collect();
    let mut trailers: Vec<Trailer> = own.into_iter().flat_map(|s| s.trailers).collect();
    let mut texts: Vec<&str> = g
        .commits
        .iter()
        .map(|c| {
            let message = capped(str_of(&c["message"]));
            if dependency_bot_email(str_of(&c["author"]["email"])) {
                subject(message)
            } else {
                message
            }
        })
        .collect();
    if let Some(p) = pull {
        let body = capped(str_of(&p["body"]));
        let mut s = Signals {
            author: actor(&p["author"]),
            branch: p["headRefName"].as_str().map(str::to_string),
            ..Signals::default()
        };
        text_flags(&mut s, body);
        parts.push(classify(Record::PullRequest, &s));
        for n in nodes(&p["recent"]) {
            let s = signals(&n["commit"]);
            parts.push(classify(Record::Commit, &s));
            trailers.extend(s.trailers);
        }
        texts.push(str_of(&p["title"]));
        if matches!(bot_name(&p["author"]), Some("dependabot" | "renovate")) {
            texts.iter_mut().for_each(|t| *t = subject(t));
        } else {
            texts.push(body);
        }
    }

    let checks = match (g.how.kind, pull) {
        (_, Some(p)) => {
            let tip = &p["tip"]["nodes"][0]["commit"];
            if tip["oid"].is_string() && tip["oid"] == p["headRefOid"] {
                check_state(tip, whole)
            } else {
                "unknown"
            }
        }
        ("direct" | "otherBranch", None) => check_state(top, whole),
        _ => "unknown",
    };
    let review = match (g.how.kind, pull) {
        (_, Some(p)) => reviews(p, whole),
        ("direct", None) => Review {
            people: "none",
            bots: "none",
            people_earlier: false,
            bots_earlier: false,
        },
        _ => UNKNOWN_REVIEW,
    };
    let merged_by = match pull {
        Some(p) => match (
            p["author"]["login"].as_str(),
            p["mergedBy"]["login"].as_str(),
        ) {
            (Some(a), Some(m)) if a.eq_ignore_ascii_case(m) => "same",
            (Some(_), Some(_)) => "another",
            _ => "unknown",
        },
        None if g.how.kind == "direct" => "notApplicable",
        None => "unknown",
    };
    let number = g.how.number;
    let merged_checks = pull.map_or("unknown", |_| check_state(top, whole));
    let failed_after_merge = checks != "failed" && merged_checks == "failed";
    let checked_at = match pull {
        Some(p) => str_of(&p["headRefOid"]),
        None => &sha,
    }
    .to_string();
    Row {
        url: match (g.how.kind, number) {
            ("pull", Some(n)) => Some(format!("https://github.com/{slug}/pull/{n}")),
            _ if valid_oid(&sha) => Some(format!("https://github.com/{slug}/commit/{sha}")),
            _ => None,
        },
        title: shown(title),
        when,
        commits: g.commits.len() as u32,
        how: g.how.clone(),
        agents: roll_up(&parts).agents,
        models: models(&trailers),
        bot: pull.and_then(|p| bot_name(&p["author"])),
        merged_by,
        checks,
        failed_after_merge,
        cancelled_after_merge: false,
        review,
        items: links(items, &texts, pull.and(number), &names),
        files: not_checked("Open the row to check its files"),
        attention: vec![],
        shas: g
            .commits
            .iter()
            .map(|c| str_of(&c["oid"]).to_string())
            .collect(),
        runs: pull.map_or_else(Vec::new, |p| run_ids(str_of(&p["body"]))),
        checked_at,
        merged_checks,
        after_known: merged_checks != "unknown" && checks != "failed",
        unconfirmed: false,
        sha,
    }
}

fn flag_attention(row: &mut Row) {
    let mut a = Vec::new();
    // either way it reached the default branch without a pull request into it
    if matches!(row.how.kind, "direct" | "otherBranch") {
        a.push("straight");
    }
    match row.checks {
        "failed" => a.push("checksFailed"),
        // nothing vouches for the change, so it counts with missing checks
        "cancelled" => a.push("checksCancelled"),
        "none" => a.push("noChecks"),
        _ => {}
    }
    if row.failed_after_merge {
        a.push("failedAfterMerge");
    }
    if !row.files.flags.is_empty() {
        a.push("riskyFiles");
    }
    row.attention = a;
}

// ---- cancelled checks ----

/// Whether everything that is not green in a commit's checks was only cancelled or went stale. `None` when not every
/// check could be read.
fn only_cancelled(gh: &Gh, slug: &str, oid: &str) -> Option<bool> {
    let (owner, name) = split_repo(slug)?;
    if !valid_oid(oid) {
        return None;
    }
    let query = format!("query={CHECKS_QUERY}");
    let owner = format!("owner={owner}");
    let name = format!("name={name}");
    let oid = format!("oid={oid}");
    let args = [
        "api",
        "graphql",
        "--hostname",
        "github.com",
        "-f",
        &query,
        "-f",
        &owner,
        "-f",
        &name,
        "-f",
        &oid,
    ];
    let answer = gh(&args, FILES_SECS, MAX_CONTEXTS_BYTES).filter(|a| a.success && !a.truncated)?;
    let body: Value = serde_json::from_str(&answer.stdout).ok()?;
    if body["errors"].as_array().is_some_and(|e| !e.is_empty()) {
        return None;
    }
    let contexts = &body["data"]["repository"]["object"]["statusCheckRollup"]["contexts"];
    let all = contexts["nodes"].as_array()?;
    if contexts["totalCount"].as_u64()? != all.len() as u64 {
        return None;
    }
    let mut cancelled = false;
    for c in all {
        let result = match c["__typename"].as_str() {
            Some("CheckRun") if c["status"] == "COMPLETED" => str_of(&c["conclusion"]),
            Some("StatusContext") => str_of(&c["state"]),
            _ => "PENDING",
        };
        match result {
            "CANCELLED" | "STALE" => cancelled = true,
            "SUCCESS" | "NEUTRAL" | "SKIPPED" => {}
            _ => return Some(false),
        }
    }
    Some(cancelled)
}

/// GitHub's rollup calls a cancelled check a failure. Read the conclusions of the failed commits, a bounded number of
/// them; what cannot be read in full stays failed.
fn confirm_failures(rows: &mut [Row], gh: &Gh, slug: &str, started: Instant) {
    let mut asked: HashMap<String, Option<bool>> = HashMap::new();
    let mut ask = |oid: &str| {
        if let Some(known) = asked.get(oid) {
            return *known;
        }
        let answer = (asked.len() < MAX_CONFIRMS && started.elapsed() < BUDGET)
            .then(|| only_cancelled(gh, slug, oid))
            .flatten();
        asked.insert(oid.to_string(), answer);
        answer
    };
    for row in rows {
        if row.checks == "failed" {
            match ask(&row.checked_at) {
                Some(true) => row.checks = "cancelled",
                Some(false) => {}
                None => row.unconfirmed = true,
            }
        }
        if row.how.kind != "pull" {
            continue;
        }
        row.after_known = row.merged_checks != "unknown" && row.checks != "failed";
        row.failed_after_merge = row.checks != "failed" && row.merged_checks == "failed";
        if row.failed_after_merge {
            match ask(&row.sha) {
                Some(true) => {
                    row.failed_after_merge = false;
                    row.cancelled_after_merge = true;
                }
                Some(false) => {}
                None => row.unconfirmed = true,
            }
        }
    }
}

// ---- changed files ----

/// The kinds [`file_flags`] gives, to read a stored flag back.
const FLAG_KINDS: [&str; 4] = [
    "check-file",
    "removed-test-file",
    "removed-test",
    "skipped-test",
];

/// The flags stored for a change whose files were all read. A merged change does not change.
fn kept(saved: &Saved, key: &str) -> Option<Files> {
    let stored: Vec<(String, String)> = saved.get(key)?;
    let flags = stored
        .into_iter()
        .map(|(kind, path)| {
            let kind = FLAG_KINDS.into_iter().find(|k| *k == kind)?;
            Some(Flag { kind, path })
        })
        .collect::<Option<_>>()?;
    Some(Files {
        state: "checked",
        flags,
        note: None,
    })
}

/// The changed files of one change: a pull request's, or else the commit's against its first parent. One page.
/// `number` is a merged pull request's.
fn change_files(
    gh: &Gh,
    slug: &str,
    sha: &str,
    number: Option<u32>,
    saved: Option<&Saved>,
) -> Files {
    let key = format!("files:{sha}:{}", number.unwrap_or(0));
    if let Some(hit) = saved.and_then(|s| kept(s, &key)) {
        return hit;
    }
    let failed = || not_checked("The changed files could not be read");
    let path = match number {
        Some(n) => format!("repos/{slug}/pulls/{n}/files?per_page={FILES_PAGE}"),
        None => format!("repos/{slug}/commits/{sha}?per_page={FILES_PAGE}"),
    };
    let args = ["api", "--hostname", "github.com", "--method", "GET", &path];
    let Some(answer) = gh(&args, FILES_SECS, MAX_FILES_BYTES).filter(|a| a.success && !a.truncated)
    else {
        return failed();
    };
    let body: Value = serde_json::from_str(&answer.stdout).unwrap_or(Value::Null);
    let list = match number {
        Some(_) => &body,
        None => &body["files"],
    };
    let Some(list) = list.as_array() else {
        return failed();
    };
    let mut flags = Vec::new();
    let unread = file_flags(list, &mut flags);
    let note = if list.len() >= FILES_PAGE {
        Some("Only the first 100 changed files were checked".to_string())
    } else if flags.len() > MAX_FLAGS {
        Some("There are more flags than are shown".to_string())
    } else {
        (unread > 0).then(|| format!("{unread} changed files had no diff to read"))
    };
    flags.truncate(MAX_FLAGS);
    let files = Files {
        state: if note.is_some() { "partial" } else { "checked" },
        flags,
        note,
    };
    if let Some(s) = saved.filter(|_| files.state == "checked") {
        let stored: Vec<(&str, &str)> = files
            .flags
            .iter()
            .map(|f| (f.kind, f.path.as_str()))
            .collect();
        s.put(&key, &stored);
    }
    files
}

/// Read the files of the newest rows, a few at a time, inside the page's time budget.
fn add_files(rows: &mut [Row], gh: &Gh, slug: &str, started: Instant, saved: Option<&Saved>) {
    let wanted: Vec<(String, Option<u32>)> = rows
        .iter()
        .take(EAGER_FILES)
        .map(|r| (r.sha.clone(), r.how.number.filter(|_| r.how.kind == "pull")))
        .collect();
    let next = AtomicUsize::new(0);
    let done: Mutex<Vec<(usize, Files)>> = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..WORKERS.min(wanted.len()) {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some((sha, number)) = wanted.get(i) else {
                    break;
                };
                if started.elapsed() >= BUDGET || !valid_oid(sha) {
                    continue;
                }
                let files = change_files(gh, slug, sha, *number, saved);
                if let Ok(mut d) = done.lock() {
                    d.push((i, files));
                }
            });
        }
    });
    for (i, files) in done.into_inner().unwrap_or_default() {
        rows[i].files = files;
    }
}

/// The risk flags of one row that was not checked with the list, for when it is opened. `number` is the row's pull
/// request when `how.kind` is `pull`, else `None`.
pub fn read_files(
    project: &Project,
    use_gh: bool,
    sha: &str,
    number: Option<u32>,
    store: Option<Store>,
) -> Result<Files, String> {
    if !valid_oid(sha) || number == Some(0) {
        return Err("that is not a commit id or pull request number".into());
    }
    let Some(slug) = slug_of(project) else {
        return Ok(not_checked(reason("noRemote")));
    };
    if !use_gh {
        return Ok(not_checked(reason("off")));
    }
    let Some(bin) = find_bin("gh") else {
        return Ok(not_checked(reason("noGh")));
    };
    let gh = move |a: &[&str], s: u64, m: u64| run_gh(&bin, a, s, m);
    let saved = store.map(|s| s.open(&slug));
    let files = change_files(&gh, &slug, sha, number, saved.as_ref());
    if let Some(s) = &saved {
        s.save();
    }
    Ok(files)
}

// ---- git alone ----

/// Said when the rows are the checked-out commit's history, which may never have landed.
pub(crate) const NO_DEFAULT: &str =
    "The default branch could not be told; this is the checked-out commit";

/// The ref that stands for the default branch here, and its name when it can be told.
fn local_default(root: &Path) -> (String, Option<String>) {
    let ask = |args: &[&str]| {
        git::run(root, args)
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };
    let exists = |full: &str| ask(&["rev-parse", "--verify", "--quiet", full]).is_some();
    if let Some(full) = ask(&["symbolic-ref", "--quiet", "refs/remotes/origin/HEAD"]) {
        if let Some(name) = full.strip_prefix("refs/remotes/origin/") {
            if exists(&full) {
                return (full.clone(), Some(name.to_string()));
            }
        }
    }
    let configured = ask(&["config", "--get", "init.defaultBranch"]);
    let mut tries = vec!["main", "master", "trunk"];
    tries.extend(configured.as_deref());
    for name in tries {
        for full in [
            format!("refs/remotes/origin/{name}"),
            format!("refs/heads/{name}"),
        ] {
            if exists(&full) {
                return (full, Some(name.to_string()));
            }
        }
    }
    ("HEAD".into(), None)
}

/// The first-parent line of the default branch as this clone has it. Nothing about pull requests, checks or reviews is
/// known, so nothing is claimed about them.
fn local(root: &Path, why: &'static str, from: Option<&str>, items: &[&Item]) -> Landed {
    let mut notes = vec![reason(why)];
    let (mut tip, default) = local_default(root);
    if default.is_none() {
        notes.push(NO_DEFAULT);
    }
    if let Some(f) = from {
        tip = f.to_string();
    }
    let limit = (LOCAL_COMMITS + 1).to_string();
    let log = git::run_limited(
        root,
        &[
            "log",
            "--first-parent",
            "-n",
            &limit,
            "--no-show-signature",
            "--format=%x00%H%x1f%ct%x1f%ae%x1f%ce%x1f%B",
            &tip,
            "--",
        ],
        LOG_SECS,
        MAX_QUERY_BYTES,
    );
    let (out, cut) = match log {
        Ok(c) if c.success => (c.stdout, c.truncated),
        _ => {
            let born = git::run(root, &["rev-parse", "--verify", "--quiet", "HEAD"]).is_ok();
            notes.push(if born {
                "The history could not be read"
            } else {
                "No commits yet"
            });
            (String::new(), false)
        }
    };
    let mut rows: Vec<Row> = out
        .split('\0')
        .filter_map(|entry| {
            let mut f = entry.splitn(5, '\u{1f}');
            let (sha, time, author, committer, message) =
                (f.next()?, f.next()?, f.next()?, f.next()?, f.next()?);
            let message = capped(message);
            let mut s = commit_signals(message);
            s.author_email = Some(author.to_string());
            s.committer_email = Some(committer.to_string());
            Some(Row {
                shas: vec![sha.to_string()],
                runs: vec![],
                checked_at: sha.to_string(),
                merged_checks: "unknown",
                after_known: false,
                unconfirmed: false,
                cancelled_after_merge: false,
                sha: sha.to_string(),
                url: None,
                title: shown(subject(message)),
                when: time.parse().ok(),
                commits: 1,
                how: How {
                    kind: "unknown",
                    number: None,
                    base: None,
                },
                agents: classify(Record::Commit, &s).agents,
                models: models(&s.trailers),
                bot: None,
                merged_by: "unknown",
                checks: "unknown",
                failed_after_merge: false,
                review: UNKNOWN_REVIEW,
                items: links(
                    items,
                    &[if dependency_bot_email(author) {
                        subject(message)
                    } else {
                        message
                    }],
                    None,
                    &[],
                ),
                files: not_checked(reason(why)),
                attention: vec![],
            })
        })
        .collect();
    // output over the cap ends inside an entry: that commit starts the next page, unless it is the only one
    if cut && rows.len() == 1 {
        notes.push("The history was too large to read further");
    }
    let older = if rows.len() > LOCAL_COMMITS || (cut && rows.len() > 1) {
        rows.pop().map(|r| r.sha)
    } else {
        None
    };
    let shallow = || {
        git::run(root, &["rev-parse", "--is-shallow-repository"]).is_ok_and(|s| s.trim() == "true")
    };
    if older.is_none() && shallow() {
        notes.push("This is a shallow clone; older history is not in it");
    }
    Landed {
        github: why,
        notes,
        default_branch: default.map(|d| shown(&d)),
        visibility: Visibility::Unknown,
        rows,
        older,
        items_checked: !items.is_empty(),
        answered_by: None,
        record: None,
    }
}

#[cfg(test)]
#[path = "landed_tests.rs"]
mod tests;
