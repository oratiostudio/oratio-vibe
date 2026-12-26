//! Whether a project's folder still has what its default branch has. The scan reads the folder as it is, on the branch that is checked
//! out, so work that was merged elsewhere shows as unfinished until the folder is updated. Nothing is fetched: this compares with the
//! default branch as this computer last saw it.

use crate::{git, scan};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;

/// How the checked-out commit differs from the default branch. Only there when that matters to what the scan read.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    /// Commits of the default branch that the folder does not have.
    pub behind: u32,
    /// Files with work items that the default branch changed since, and that read differently here.
    pub newer: Vec<String>,
    /// Files with work items that this other branch changed and the default branch does not have yet.
    pub unmerged: Vec<String>,
    /// The files could not be compared, so nothing is known about the two lists.
    pub unknown: bool,
}

/// `None` when the folder has all of the default branch and no items of its own, or when that cannot be told.
/// `trackers` are the files that the scan takes rows from, besides those with the name of a tracker.
pub(crate) fn read(
    root: &Path,
    default: &str,
    branch: Option<&str>,
    trackers: &[String],
) -> Option<Folder> {
    let base = base(root, default)?;
    let count = |range: &str| -> Option<u32> {
        let out = git::run(root, &["rev-list", "--count", range, "--"]).ok()?;
        out.trim().parse().ok()
    };
    let behind = count(&format!("HEAD..{base}"))?;
    let elsewhere = branch != Some(default) && count(&format!("{base}..HEAD"))? > 0;
    if behind == 0 && !elsewhere {
        return None;
    }
    let files = compare(root, &base, behind > 0, elsewhere, trackers);
    let unknown = files.is_none();
    let (newer, unmerged) = files.unwrap_or_default();
    let folder = Folder {
        behind,
        newer,
        unmerged,
        unknown,
    };
    (folder != Folder::default()).then_some(folder)
}

/// The files with work items that are newer on the default branch, and those that only this branch changed. `None` when git cannot
/// tell: no common history, or a partial clone without the trees.
fn compare(
    root: &Path,
    base: &str,
    behind: bool,
    elsewhere: bool,
    trackers: &[String],
) -> Option<(Vec<String>, Vec<String>)> {
    // what reads the same on both sides is no difference, however it got there: a squash merge is a commit of its own
    let differs: HashSet<String> = changed(root, &["HEAD", base])?
        .into_iter()
        .filter(|f| trackers.contains(f) || scan::is_named_tracker(f))
        .collect();
    let since = |wanted: bool, range: String| -> Option<Vec<String>> {
        if !wanted || differs.is_empty() {
            return Some(vec![]);
        }
        let mut files = changed(root, &[&range])?;
        files.retain(|f| differs.contains(f));
        Some(files)
    };
    Some((
        since(behind, format!("HEAD...{base}"))?,
        since(elsewhere, format!("{base}...HEAD"))?,
    ))
}

/// The newest of the default branch that this computer knows: the remote's, or the local one where that has all of it.
fn base(root: &Path, default: &str) -> Option<String> {
    let known = |r: String| {
        git::run(root, &["rev-parse", "--verify", "--quiet", &r])
            .ok()
            .map(|_| r)
    };
    let local = known(format!("refs/heads/{default}"));
    let Some(remote) = known(format!("refs/remotes/origin/{default}")) else {
        return local;
    };
    let ahead = local
        .filter(|l| git::run(root, &["merge-base", "--is-ancestor", &remote, l.as_str()]).is_ok());
    Some(ahead.unwrap_or(remote))
}

/// The files that differ, from the repository's trees alone.
fn changed(root: &Path, between: &[&str]) -> Option<Vec<String>> {
    let mut args = vec!["diff", "--name-only", "--no-renames", "-z"];
    args.extend(between);
    args.push("--");
    let out = git::run(root, &args).ok()?;
    let files = out.split('\0').filter(|f| !f.is_empty());
    Some(files.map(String::from).collect())
}

#[cfg(test)]
#[path = "folder_tests.rs"]
mod tests;
