//! Product timeline: roadmap progress over time from the tracker files' git history, with the lead time and coding agent
//! of each finished item (spec: docs/specs/lead-runner.md, section 4.7).
//!
//! Read-only like the rest of the crate: only `git` query commands. History is the first-parent line of `HEAD`, so a
//! change counts when it landed on the checked-out branch. Pull request data comes from [`crate::activity`]; nothing
//! else is asked of GitHub. Attribution is for reporting and **never grants trust** (see [`crate::agents`]).

use crate::activity::{commit_signals, PullState, RepoActivity};
use crate::agents::{classify, roll_up, Attribution, Classification, Kind};
use crate::git;
use crate::manifest::{ManifestState, TrackerKind};
use crate::model::{Counts, Item, Project, State};
use crate::parse;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Component, Path};

/// Most recent commits that changed a tracker file.
pub const MAX_HISTORY: usize = 300;
/// As the scanner: a larger tracker file is not read.
const MAX_FILE_BYTES: usize = 600_000;
/// A reworded row is matched by its start or by its likeness, when it is at least this long.
const MIN_PREFIX: usize = 12;
/// How alike (percent of shared letter pairs) a reworded row must be to the one that went.
const SIMILAR: u32 = 80;
/// How alike a row with the same id must be to count as the same row on a merged branch.
const SIMILAR_ID: u32 = 50;
/// Beyond this many old and new unmatched rows multiplied, only rows with an equal id or text are matched.
const MAX_PAIRS: usize = 20_000;
/// Commits of a merged branch looked at to find the one that ticked a row.
const MAX_BRANCH_COMMITS: usize = 50;
/// The first git that obeys `GIT_NO_LAZY_FETCH`.
const NO_LAZY_FETCH_SINCE: (u32, u32) = (2, 45);

/// The tracker as it stood after the last change of one day (UTC).
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Point {
    /// Seconds since the Unix epoch.
    pub ts: i64,
    pub sha: String,
    pub counts: Counts,
    pub percent: u32,
}

/// Where an item's agents were read from.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Source {
    /// The merged pull requests the row cites.
    Pulls,
    /// The commit that ticked the row: who ticked it, which need not be who built it.
    Commit,
    None,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DoneItem {
    /// Text from the repository: callers mask it for a private one.
    pub text: String,
    pub row_id: Option<String>,
    pub file: String,
    pub line: u32,
    /// When the row turned done. `None` when that was not seen: already done in the oldest version read or in a tracker
    /// file that arrived with it ticked, or ticked while the file could not be read.
    pub done_at: Option<i64>,
    /// From the row first being recorded unfinished to done. Not the time spent working on it.
    pub open_secs: Option<i64>,
    /// From the first commit of the cited pull requests to the last merge.
    pub lead_time_secs: Option<i64>,
    /// The cited pull requests that were read and merged.
    pub pulls: Vec<u32>,
    pub source: Source,
    /// Empty means unknown, never "a person".
    pub agents: Vec<Attribution>,
    pub conflict: bool,
    /// A cited pull request's commits could not be read, so signals may be missing.
    pub commits_unread: bool,
}

/// A merged pull request among those read. No title or branch, so there is nothing to mask.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Merge {
    pub number: u32,
    /// Seconds since the Unix epoch.
    pub merged_at: i64,
    /// From the first commit to the merge; `None` when the commits were not read.
    pub lead_time_secs: Option<i64>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Timeline {
    /// `ok` | `no-history` | `no-tracker` | `remote-only` | `partial-clone` | `error: ...`
    pub status: String,
    /// Oldest first.
    pub points: Vec<Point>,
    /// Finished rows of the newest committed tracker, most recently finished first.
    pub done: Vec<DoneItem>,
    /// Older history exists than was read (or the clone is shallow).
    pub limited: bool,
    /// Some version of a tracker file could not be read.
    pub incomplete: bool,
    /// [`RepoActivity::github`] of the pull request data used.
    pub github: String,
    /// A finished row cites a number that may be a pull request older than those read.
    pub pulls_limited: bool,
    /// The merged pull requests read, oldest merge first.
    pub merged: Vec<Merge>,
    /// Set when the pull request list was cut: merges before this time can be missing from `merged`.
    pub merged_since: Option<i64>,
}

struct Row {
    item: Item,
    /// [`key`] of the text.
    key: String,
    added: Option<i64>,
    done_at: Option<i64>,
    /// The commit on the checked-out branch that the row turned done in, and the row as it was then: it can be reworded
    /// or moved later.
    ticked: Option<(String, Item)>,
}

struct Commit {
    sha: String,
    ts: i64,
    /// Path and whether the commit deleted it.
    changed: Vec<(String, bool)>,
}

/// The text a row is known by across versions: without the pull request mentions added on ticking, and its goal, value and effort.
fn key(item: &Item) -> String {
    known_by(&crate::planning::without_marks(item.unmarked()))
}

/// The same with its goal, value and effort: they can be all that tells two rows apart.
fn marked_key(item: &Item) -> String {
    // the text can be of a priority and a value alone, and then the key says which row it is
    format!("{}\n{}", known_by(&item.text), key(item))
}

fn known_by(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    // drop bracketed groups that cite a pull request
    while let Some(open) = rest.find('(') {
        let Some(len) = rest[open..].find(')') else {
            break;
        };
        let group = &rest[open..=open + len];
        out.push_str(&rest[..open]);
        if parse::pr_refs(group).is_empty() {
            out.push_str(group);
        }
        rest = &rest[open + len + 1..];
    }
    out.push_str(rest);
    out.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_end_matches(['.', ',', ';', ':'])
        .to_lowercase()
}

/// A plain relative path: nothing that leaves the project.
fn safe(path: &str) -> bool {
    !path.is_empty()
        && Path::new(path)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
}

/// The files the project's current rows come from, and the roadmap files that hold none now: rows can have moved out of
/// them. Issues have no file, and owner or decision trackers are not progress. Empty when no file holds a row.
fn tracker_files(p: &Project) -> Vec<String> {
    let mut files: BTreeSet<String> = p
        .items
        .iter()
        .filter(|i| i.kind != crate::model::Kind::Issue && safe(&i.file))
        .map(|i| i.file.clone())
        .collect();
    if files.is_empty() || p.remote_only {
        return files.into_iter().collect();
    }
    let declared = match &p.manifest {
        ManifestState::Valid(m) => m.trackers.as_slice(),
        _ => &[],
    };
    let root = Path::new(&p.path);
    let mut named = vec![];
    crate::scan::collect_trackers(root, root, 0, &mut named);
    // spec files are left out: there are many, and each would use up some of the history read
    named.retain(|f| {
        parse::role_for(f).is_some_and(|r| !r.spec)
            && declared
                .iter()
                .all(|t| t.path.trim_start_matches("./") != f)
    });
    files.extend(named);
    files.extend(
        declared
            .iter()
            .filter(|t| t.kind == TrackerKind::Roadmap)
            .map(|t| t.path.trim_start_matches("./").to_string())
            .filter(|f| safe(f) && root.join(f).is_file()),
    );
    files.into_iter().collect()
}

fn parse_file(p: &Project, path: &str, text: &str) -> Vec<Item> {
    let declared = match &p.manifest {
        ManifestState::Valid(m) => m
            .trackers
            .iter()
            .find(|t| t.path.trim_start_matches("./") == path),
        _ => None,
    };
    let role = match declared {
        Some(t) if t.kind == TrackerKind::Roadmap => Some(parse::role_for_kind(path, t.kind)),
        _ => parse::role_for(path),
    };
    role.map(|r| parse::parse_markdown(path, text, &r))
        .unwrap_or_default()
}

/// Newest last. The flag says more commits exist than `max`.
fn history(root: &Path, files: &[String], max: usize) -> Result<(Vec<Commit>, bool), String> {
    let n = (max + 1).to_string();
    let specs: Vec<String> = files.iter().map(|f| format!(":(literal){f}")).collect();
    let mut args = vec![
        "-c",
        "core.quotePath=false",
        // with one path, `log.follow` would turn renames on again
        "-c",
        "log.follow=false",
        "log",
        "--first-parent",
        "--diff-merges=first-parent",
        "--no-renames",
        "--no-show-signature",
        "--name-status",
        "--format=%x00%H%x1f%ct",
        "-n",
        &n,
        "HEAD",
        "--",
    ];
    args.extend(specs.iter().map(String::as_str));
    let out = git::run(root, &args)?;
    let mut commits: Vec<Commit> = out
        .split('\0')
        .filter_map(|entry| {
            let mut lines = entry.lines();
            let (sha, ts) = lines.next()?.split_once('\u{1f}')?;
            Some(Commit {
                sha: sha.to_string(),
                ts: ts.parse().ok()?,
                changed: lines
                    .filter_map(|l| {
                        let (status, path) = l.split_once('\t')?;
                        Some((path.to_string(), status == "D"))
                    })
                    .collect(),
            })
        })
        .collect();
    let more = commits.len() > max;
    commits.truncate(max);
    commits.reverse();
    // a commit dated before the one it follows counts at that one's time, so days stay in order
    let mut latest = i64::MIN;
    for c in &mut commits {
        latest = latest.max(c.ts);
        c.ts = latest;
    }
    Ok((commits, more))
}

/// Share of the letter pairs two texts have in common, in percent.
fn likeness(a: &str, b: &str) -> u32 {
    fn pairs(s: &str) -> Vec<(char, char)> {
        let mut v: Vec<_> = s.chars().zip(s.chars().skip(1)).collect();
        v.sort_unstable();
        v
    }
    let (a, b) = (pairs(a), pairs(b));
    let (mut i, mut j, mut shared) = (0, 0, 0);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => (i, j, shared) = (i + 1, j + 1, shared + 1),
        }
    }
    (200 * shared / (a.len() + b.len()).max(1)) as u32
}

/// The numbers in a text: "release 1.2" and "release 1.3" are different rows however alike.
fn numbers(s: &str) -> Vec<&str> {
    s.split(|c: char| !c.is_ascii_digit())
        .filter(|n| !n.is_empty())
        .collect()
}

/// How well a new row continues an old one that no row of the same file and text continues: higher is better.
fn pairing(old: &Row, item: &Item, new: &str, fuzzy: bool) -> Option<(u8, u32)> {
    let same_file = old.item.file == item.file;
    if old.key == new {
        return Some((3, 0));
    }
    match (&old.item.row_id, &item.row_id) {
        // an id can repeat in a list, so the most alike row takes it
        (Some(a), Some(b)) if a == b => {
            Some((2, likeness(&old.key, new) + u32::from(same_file) * 101))
        }
        (Some(_), Some(_)) => None,
        _ if !same_file || old.key.len().min(new.len()) < MIN_PREFIX => None,
        _ if new.starts_with(&old.key) || old.key.starts_with(new) => Some((1, 0)),
        // a finished row is not reopened by a row that only looks like it
        _ if !fuzzy || (old.item.state == State::Done && item.state != State::Done) => None,
        _ => Some((0, likeness(&old.key, new)))
            .filter(|(_, l)| *l >= SIMILAR && numbers(&old.key) == numbers(new)),
    }
}

/// What a version of the tracker does not show about its rows.
#[derive(Default)]
struct Unseen {
    /// Files first read here, and whether that leaves the age of their open rows unknown too.
    arrived: BTreeMap<String, bool>,
    /// Files whose previous version could not be read.
    gap: BTreeSet<String>,
}

/// Match the rows of a new version to the ones before it, and date what turned done.
fn advance(before: Vec<Row>, items: Vec<Item>, commit: &Commit, unseen: &Unseen) -> Vec<Row> {
    let mut old: Vec<Option<Row>> = before.into_iter().map(Some).collect();
    let keys: Vec<String> = items.iter().map(key).collect();
    let mut found: Vec<Option<Row>> = items.iter().map(|_| None).collect();
    // the same text in the same file. It can repeat ("Write tests" under each phase), so first under the same heading
    // and as done as it was, then under the same heading, then as done, then any. A row with the same goal, value and effort goes first
    let marked: Vec<String> = items.iter().map(marked_key).collect();
    let old_marked = old.iter().flatten().map(|r| marked_key(&r.item));
    let old_marked: Vec<String> = old_marked.collect();
    for by in 0..8 {
        let (by_marks, by_section, by_done) = (by < 4, by % 4 < 2, by % 2 == 0);
        let group = |i: &Item, k: &str| {
            (
                i.file.clone(),
                k.to_string(),
                by_section.then(|| i.section.clone()),
                by_done.then(|| i.state == State::Done),
            )
        };
        let mut exact: HashMap<_, Vec<usize>> = HashMap::new();
        for (n, r) in old.iter().enumerate().rev() {
            if let Some(r) = r {
                let k = if by_marks { &old_marked[n] } else { &r.key };
                exact.entry(group(&r.item, k)).or_default().push(n);
            }
        }
        let new = if by_marks { &marked } else { &keys };
        for (n, (i, k)) in items.iter().zip(new).enumerate() {
            if found[n].is_none() {
                if let Some(o) = exact.get_mut(&group(i, k)).and_then(Vec::pop) {
                    found[n] = old[o].take();
                }
            }
        }
    }
    // then a row moved to another tracker file, or reworded: best pairs first
    let new_left: Vec<usize> = (0..items.len()).filter(|&n| found[n].is_none()).collect();
    let old_left: Vec<usize> = (0..old.len()).filter(|&n| old[n].is_some()).collect();
    let fuzzy = new_left.len().saturating_mul(old_left.len()) <= MAX_PAIRS;
    let mut pairs = vec![];
    for &n in &new_left {
        for &o in &old_left {
            let score = old[o]
                .as_ref()
                .and_then(|r| pairing(r, &items[n], &keys[n], fuzzy));
            if let Some(score) = score {
                pairs.push((std::cmp::Reverse(score), n, o));
            }
        }
    }
    pairs.sort_unstable();
    for (_, n, o) in pairs {
        if found[n].is_none() {
            found[n] = old[o].take();
        }
    }
    items
        .into_iter()
        .zip(keys)
        .zip(found)
        .map(|((item, key), was)| {
            let done = item.state == State::Done;
            let was_done = was.as_ref().is_some_and(|r| r.item.state == State::Done);
            let arrived = was
                .is_none()
                .then(|| unseen.arrived.get(&item.file))
                .flatten();
            let gap = unseen.gap.contains(&item.file);
            let added = match &was {
                Some(r) => r.added,
                None => (!done && !gap && arrived != Some(&true)).then_some(commit.ts),
            };
            let (done_at, ticked) = match was {
                Some(r) if done && was_done => (r.done_at, r.ticked),
                // a row that arrives ticked with its file, or after a gap, was ticked at a time not known
                _ if done && !gap && arrived.is_none() => {
                    (Some(commit.ts), Some((commit.sha.clone(), item.clone())))
                }
                _ => (None, None),
            };
            Row {
                item,
                key,
                added,
                done_at,
                ticked,
            }
        })
        .collect()
}

/// Is the row ticked in this version of its file? By its text, under its heading if the text repeats; else by its id,
/// which can repeat too, so only for a row that reads alike.
fn ticked_in(items: &[Item], row: &Item) -> bool {
    let wanted = key(row);
    let marked = marked_key(row);
    let mut same: Vec<&Item> = items.iter().filter(|i| marked_key(i) == marked).collect();
    if same.is_empty() {
        same = items.iter().filter(|i| key(i) == wanted).collect();
        // rows that only their goals tell apart: nothing says which one it was
        if same.len() > 1 {
            same.clear();
        }
    }
    if !same.is_empty() {
        let here = same.iter().any(|i| i.section == row.section);
        return same
            .iter()
            .any(|i| (!here || i.section == row.section) && i.state == State::Done);
    }
    items
        .iter()
        .filter(|i| i.row_id.is_some() && i.row_id == row.row_id)
        .map(|i| (likeness(&key(i), &wanted), i.state == State::Done))
        .max()
        .is_some_and(|(alike, done)| done && alike >= SIMILAR_ID)
}

/// The commit that ticked `row`, which landed with `sha`: for a merge, the one on the merged branch. `sha` itself when
/// the branch does not show which.
fn ticking_commit(
    root: &Path,
    p: &Project,
    sha: &str,
    row: &Item,
    versions: &mut HashMap<(String, String), Option<Vec<Item>>>,
) -> String {
    let range = format!("{sha}^1..{sha}^2");
    let spec = format!(":(literal){}", row.file);
    // one more than is looked at, to know whether there are more; fails for a commit with one parent
    let branch = git::run(
        root,
        &[
            "-c",
            "log.follow=false",
            "log",
            "--topo-order",
            "--no-show-signature",
            "--format=%H",
            "-n",
            &(MAX_BRANCH_COMMITS + 1).to_string(),
            &range,
            "--",
            &spec,
        ],
    )
    .unwrap_or_default();
    let mut ticked = None;
    // newest first, for as long as the row is still ticked
    for (n, commit) in branch.lines().enumerate() {
        let items = versions
            .entry((commit.to_string(), row.file.clone()))
            .or_insert_with(|| read_version(root, p, commit, &row.file));
        // still ticked past the last commit looked at, or in a version that cannot be read: not known
        let Some(items) = items.as_ref().filter(|_| n < MAX_BRANCH_COMMITS) else {
            return sha.to_string();
        };
        if !ticked_in(items, row) {
            break;
        }
        ticked = Some(commit.to_string());
    }
    ticked.unwrap_or_else(|| sha.to_string())
}

/// The rows of one tracker file as of one commit, or `None` when it cannot be read.
fn read_version(root: &Path, p: &Project, sha: &str, path: &str) -> Option<Vec<Item>> {
    let text = git::run(root, &["cat-file", "blob", &format!("{sha}:{path}")]).ok()?;
    (text.len() <= MAX_FILE_BYTES).then(|| parse_file(p, path, &text))
}

/// A partial clone read with a git that cannot be told not to fetch: reading its history would write to it.
pub(crate) fn would_fetch(root: &Path, git_version: &str) -> bool {
    let promisor = git::run(
        root,
        &[
            "config",
            "--get-regexp",
            r"^(remote\..*\.promisor|extensions\.partialclone)$",
        ],
    )
    .is_ok_and(|s| !s.trim().is_empty());
    let version = git_version.split_whitespace().nth(2).and_then(|v| {
        let mut parts = v.split('.');
        Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
    });
    promisor && version.is_none_or(|v: (u32, u32)| v < NO_LAZY_FETCH_SINCE)
}

fn commit_classification(root: &Path, sha: &str) -> Option<Classification> {
    let out = git::run(
        root,
        &[
            "log",
            "-1",
            "--no-show-signature",
            "--format=%ae%x1f%ce%x1f%B",
            sha,
        ],
    )
    .ok()?;
    let mut f = out.splitn(3, '\u{1f}');
    let (author, committer, message) = (f.next()?, f.next()?, f.next()?);
    let mut s = commit_signals(message);
    s.author_email = Some(author.to_string());
    s.committer_email = Some(committer.to_string());
    Some(classify(Kind::Commit, &s))
}

/// The row cites a number that may be a pull request too old to have been read.
fn cites_unread(row: &Row, activity: &RepoActivity) -> bool {
    activity.older_pulls
        && row
            .item
            .refs
            .iter()
            .any(|n| activity.pulls.iter().all(|p| p.number != *n))
}

fn done_item(
    row: &Row,
    activity: &RepoActivity,
    commit: impl FnOnce(&Row) -> Option<Classification>,
) -> DoneItem {
    let cited: Vec<_> = activity
        .pulls
        .iter()
        .filter(|p| p.state == PullState::Merged && row.item.refs.contains(&p.number))
        .collect();
    // every cited pull request must be there, or the time is shorter than the truth
    let first = cited
        .iter()
        .map(|p| Some(p.merged_at? - p.lead_time_secs?))
        .collect::<Option<Vec<_>>>()
        .and_then(|starts| starts.into_iter().min())
        .filter(|_| !cites_unread(row, activity));
    let last = cited.iter().filter_map(|p| p.merged_at).max();
    let (source, found) = if cited.is_empty() {
        match commit(row) {
            Some(c) => (Source::Commit, c),
            None => (Source::None, Classification::default()),
        }
    } else {
        let each: Vec<Classification> = cited
            .iter()
            .map(|p| Classification {
                agents: p.agents.clone(),
                conflict: p.conflict,
            })
            .collect();
        (Source::Pulls, roll_up(&each))
    };
    DoneItem {
        text: row.item.title().to_string(),
        row_id: row.item.row_id.clone(),
        file: row.item.file.clone(),
        line: row.item.line,
        done_at: row.done_at,
        open_secs: row.added.zip(row.done_at).map(|(a, d)| (d - a).max(0)),
        // a squash or merge leaves no first commit when the commits were not read
        lead_time_secs: last.zip(first).map(|(l, f)| (l - f).max(0)),
        pulls: cited.iter().map(|p| p.number).collect(),
        source,
        agents: found.agents,
        conflict: found.conflict,
        commits_unread: cited.iter().any(|p| !p.commits_read),
    }
}

fn empty(status: String, activity: &RepoActivity) -> Timeline {
    Timeline {
        status,
        points: vec![],
        done: vec![],
        limited: false,
        incomplete: false,
        github: activity.github.clone(),
        pulls_limited: false,
        merged: merges(activity),
        merged_since: activity.pulls_since,
    }
}

fn merges(activity: &RepoActivity) -> Vec<Merge> {
    let mut merged: Vec<Merge> = activity
        .pulls
        .iter()
        .filter(|p| p.state == PullState::Merged)
        .filter_map(|p| {
            Some(Merge {
                number: p.number,
                merged_at: p.merged_at?,
                lead_time_secs: p.lead_time_secs,
            })
        })
        .collect();
    merged.sort_by_key(|m| (m.merged_at, m.number));
    merged
}

/// The timeline of one project. `activity` is what [`crate::activity::read`] gave for the same project.
pub fn read(p: &Project, activity: &RepoActivity) -> Timeline {
    read_bounded(p, activity, MAX_HISTORY)
}

fn read_bounded(p: &Project, activity: &RepoActivity, max: usize) -> Timeline {
    if p.remote_only {
        return empty("remote-only".into(), activity);
    }
    let files = tracker_files(p);
    if files.is_empty() {
        return empty("no-tracker".into(), activity);
    }
    if !p.git {
        return empty("no-history".into(), activity);
    }
    let root = Path::new(&p.path);
    let version = git::run(root, &["--version"]).unwrap_or_default();
    if would_fetch(root, &version) {
        return Timeline {
            incomplete: true,
            ..empty("partial-clone".into(), activity)
        };
    }
    let (commits, more) = match history(root, &files, max) {
        Ok(found) => found,
        Err(e) => return empty(format!("error: {e}"), activity),
    };
    if commits.is_empty() {
        return empty("no-history".into(), activity);
    }
    let shallow =
        git::run(root, &["rev-parse", "--is-shallow-repository"]).is_ok_and(|s| s.trim() == "true");
    let mut incomplete = false;
    let mut versions: BTreeMap<String, Vec<Item>> = BTreeMap::new();
    let mut rows: Vec<Row> = vec![];
    let mut points: Vec<Point> = vec![];
    let mut unread: BTreeSet<String> = BTreeSet::new();
    for (n, commit) in commits.iter().enumerate() {
        // the oldest version read needs every file; after it only what changed
        let changed: Vec<(String, bool)> = if n == 0 {
            // ls-tree takes plain paths, not pathspec magic
            let mut args = vec![
                "-c",
                "core.quotePath=false",
                "ls-tree",
                "--name-only",
                "--full-tree",
                &commit.sha,
                "--",
            ];
            args.extend(files.iter().map(String::as_str));
            match git::run(root, &args) {
                Ok(out) => out.lines().map(|l| (l.to_string(), false)).collect(),
                Err(_) => {
                    incomplete = true;
                    unread.extend(files.iter().cloned());
                    vec![]
                }
            }
        } else {
            commit.changed.clone()
        };
        let mut unseen = Unseen::default();
        for (path, deleted) in changed {
            if !files.contains(&path) {
                continue;
            }
            if deleted {
                versions.remove(&path);
                unread.remove(&path);
                continue;
            }
            let Some(items) = read_version(root, p, &commit.sha, &path) else {
                // keep the last version that could be read
                incomplete = true;
                unread.insert(path);
                continue;
            };
            if unread.remove(&path) {
                unseen.gap.insert(path.clone());
            }
            if versions.get(&path).is_none_or(Vec::is_empty) {
                // a file that turns up with ticked rows is an older list renamed or imported; and a cut history
                // does not show since when the rows of its oldest version were there
                let age_unknown = if n == 0 {
                    more || shallow
                } else {
                    items.iter().any(|i| i.state == State::Done)
                };
                unseen.arrived.insert(path.clone(), age_unknown);
            }
            versions.insert(path, items);
        }
        let items: Vec<Item> = versions.values().flatten().cloned().collect();
        rows = advance(rows, items, commit, &unseen);
        let mut counts = Counts::default();
        for r in &rows {
            match r.item.state {
                State::Done => counts.done += 1,
                State::Partial => counts.partial += 1,
                State::Todo => counts.todo += 1,
                State::Blocked => counts.blocked += 1,
            }
        }
        let point = Point {
            ts: commit.ts,
            sha: commit.sha.clone(),
            counts,
            percent: counts.percent(),
        };
        match points.last_mut() {
            Some(last) if last.ts.div_euclid(86_400) == commit.ts.div_euclid(86_400) => {
                *last = point
            }
            _ => points.push(point),
        }
    }
    let mut seen: HashMap<String, Option<Classification>> = HashMap::new();
    let mut branch_versions = HashMap::new();
    let finished = || rows.iter().filter(|r| r.item.state == State::Done);
    let mut done: Vec<DoneItem> = finished()
        .map(|r| {
            done_item(r, activity, |r| {
                let (landed, as_ticked) = r.ticked.as_ref()?;
                let sha = ticking_commit(root, p, landed, as_ticked, &mut branch_versions);
                seen.entry(sha)
                    .or_insert_with_key(|sha| commit_classification(root, sha))
                    .clone()
            })
        })
        .collect();
    done.sort_by_key(|d| std::cmp::Reverse(d.done_at));
    Timeline {
        status: "ok".into(),
        points,
        done,
        limited: more || shallow,
        incomplete,
        github: activity.github.clone(),
        pulls_limited: finished().any(|r| cites_unread(r, activity)),
        merged: merges(activity),
        merged_since: activity.pulls_since,
    }
}

#[cfg(test)]
#[path = "timeline_tests.rs"]
mod tests;
