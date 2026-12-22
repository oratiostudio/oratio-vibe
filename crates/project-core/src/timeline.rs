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
/// A row reworded as it was ticked is matched by its start, when that is at least this long.
const MIN_PREFIX: usize = 12;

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
    /// When the row turned done. `None` when it was already done in the oldest version read.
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

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Timeline {
    /// `ok` | `no-history` | `no-tracker` | `remote-only` | `error: ...`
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
}

struct Row {
    item: Item,
    ident: String,
    added: Option<i64>,
    done_at: Option<i64>,
    done_sha: Option<String>,
}

struct Commit {
    sha: String,
    ts: i64,
    /// Path and whether the commit deleted it.
    changed: Vec<(String, bool)>,
}

/// What a row is known by across versions: its row id, or its text without the pull request mentions added on ticking.
fn ident(item: &Item) -> String {
    if let Some(id) = &item.row_id {
        return format!("#{id}");
    }
    let mut out = String::new();
    let mut rest = item.text.as_str();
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

/// The files the project's current rows come from. Issues have no file, and owner or decision trackers are not progress.
fn tracker_files(p: &Project) -> Vec<String> {
    p.items
        .iter()
        .filter(|i| i.kind != crate::model::Kind::Issue && safe(&i.file))
        .map(|i| i.file.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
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
    Ok((commits, more))
}

/// Match the rows of a new version to the ones before it, and date what turned done.
fn advance(before: Vec<Row>, items: Vec<Item>, commit: &Commit, first: bool) -> Vec<Row> {
    let mut old: Vec<Option<Row>> = before.into_iter().map(Some).collect();
    let mut exact: HashMap<(String, String), Vec<usize>> = HashMap::new();
    for (n, r) in old.iter().enumerate().rev() {
        if let Some(r) = r {
            exact
                .entry((r.item.file.clone(), r.ident.clone()))
                .or_default()
                .push(n);
        }
    }
    let idents: Vec<String> = items.iter().map(ident).collect();
    let mut found: Vec<Option<Row>> = items
        .iter()
        .zip(&idents)
        .map(|(i, id)| {
            let n = exact.get_mut(&(i.file.clone(), id.clone()))?.pop()?;
            old[n].take()
        })
        .collect();
    // then a row moved to another tracker file, or reworded by adding to it
    for ((item, id), slot) in items.iter().zip(&idents).zip(&mut found) {
        if slot.is_some() {
            continue;
        }
        *slot = old
            .iter_mut()
            .find(|o| {
                o.as_ref().is_some_and(|r| {
                    let reworded = r.item.file == item.file
                        && r.ident.len().min(id.len()) >= MIN_PREFIX
                        && (id.starts_with(&r.ident) || r.ident.starts_with(id.as_str()));
                    r.ident == *id || reworded
                })
            })
            .and_then(Option::take);
    }
    items
        .into_iter()
        .zip(idents)
        .zip(found)
        .map(|((item, ident), was)| {
            let done = item.state == State::Done;
            let was_done = was.as_ref().is_some_and(|r| r.item.state == State::Done);
            let added = match &was {
                Some(r) => r.added,
                None => (!done).then_some(commit.ts),
            };
            let (done_at, done_sha) = match was {
                Some(r) if done && was_done => (r.done_at, r.done_sha),
                // in the oldest version read, when it was ticked is not known
                _ if done && !first => (Some(commit.ts), Some(commit.sha.clone())),
                _ => (None, None),
            };
            Row {
                item,
                ident,
                added,
                done_at,
                done_sha,
            }
        })
        .collect()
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

fn done_item(
    row: &Row,
    activity: &RepoActivity,
    commit: impl FnOnce(&str) -> Option<Classification>,
) -> DoneItem {
    let cited: Vec<_> = activity
        .pulls
        .iter()
        .filter(|p| p.state == PullState::Merged && row.item.refs.contains(&p.number))
        .collect();
    let first = cited
        .iter()
        .filter_map(|p| Some(p.merged_at? - p.lead_time_secs?))
        .min();
    let last = cited.iter().filter_map(|p| p.merged_at).max();
    let (source, found) = if cited.is_empty() {
        match row.done_sha.as_deref().and_then(commit) {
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
        text: row.item.text.clone(),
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
    }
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
                    vec![]
                }
            }
        } else {
            commit.changed.clone()
        };
        for (path, deleted) in changed {
            if !files.contains(&path) {
                continue;
            }
            if deleted {
                versions.remove(&path);
                continue;
            }
            match git::run(
                root,
                &["cat-file", "blob", &format!("{}:{path}", commit.sha)],
            ) {
                Ok(text) if text.len() <= MAX_FILE_BYTES => {
                    let items = parse_file(p, &path, &text);
                    versions.insert(path, items);
                }
                // keep the last version that could be read
                _ => incomplete = true,
            }
        }
        let items: Vec<Item> = versions.values().flatten().cloned().collect();
        rows = advance(rows, items, commit, n == 0);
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
    let mut done: Vec<DoneItem> = rows
        .iter()
        .filter(|r| r.item.state == State::Done)
        .map(|r| {
            done_item(r, activity, |sha| {
                seen.entry(sha.to_string())
                    .or_insert_with(|| commit_classification(root, sha))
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
    }
}

#[cfg(test)]
#[path = "timeline_tests.rs"]
mod tests;
