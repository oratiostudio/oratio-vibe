//! Bring one project's checked-out branch up to date with `origin`, only when the owner clicks. A fast-forward only.
//!
//! [`look`] reads what would come in. [`apply`] moves the branch and its files, and only if the branch and the commit are
//! still the ones that were shown. Neither talks to the network: the window fetches first (`fetch.rs`).
//!
//! It never merges, rebases, stashes, resets or forces. It refuses uncommitted changes, a branch with its own commits, a
//! detached HEAD, a running coding agent, and a repository whose files or configuration would make git run a program.
//! The machine's git configuration is not read for the update itself; the few settings that decide how files are written
//! are read first and passed on, so that a checkout looks as `git pull` in a terminal would leave it.

use crate::fetch;
use project_core::settings::{self, Saved};
use serde::Serialize;
use std::path::{Path, PathBuf};

const SHOWN: usize = 30;
const NOT_READ: &str = "git could not read this folder, so nothing was changed.";

/// Settings that change how git writes or compares files, taken over from the owner's own git configuration.
const KEPT: [&str; 6] = [
    "core.autocrlf",
    "core.eol",
    "core.filemode",
    "core.symlinks",
    "core.longpaths",
    "core.excludesfile",
];

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Incoming {
    pub branch: String,
    /// The remote-tracking branch it moves to, such as `origin/main`.
    pub from: String,
    pub head: String,
    pub target: String,
    /// All of them; `subjects` holds the newest ones.
    pub count: usize,
    pub subjects: Vec<String>,
}

/// The project's folder, when the saved scan finds it.
fn scanned(data: &Path, project: &str) -> Result<PathBuf, String> {
    let Saved::Read(saved) = settings::read(data) else {
        return Err(
            "The folder to scan is not saved, so nothing is updated. Press Scan first.".into(),
        );
    };
    let dir = std::fs::canonicalize(project).map_err(|_| "The project's folder was not found.")?;
    crate::cleanup::in_scan(&saved.root, &dir)
        .map_err(|_| "This project is not one the current scan found, so it is not updated.")?;
    // without the `\\?\` of Windows, which not every program that is asked about the folder takes
    Ok(PathBuf::from(crate::launch::strip_verbatim(
        &dir.to_string_lossy(),
    )))
}

pub fn look(data: &Path, project: &str) -> Result<Incoming, String> {
    let dir = scanned(data, project)?;
    incoming(&dir, &settings_of(&dir))
}

/// `busy` says whether a coding agent is working in the folder.
pub fn apply(
    data: &Path,
    project: &str,
    head: &str,
    target: &str,
    busy: &dyn Fn(&Path) -> Result<(), String>,
) -> Result<usize, String> {
    let dir = scanned(data, project)?;
    forward(&dir, head, target, &settings_of(&dir), busy)
}

fn settings_of(dir: &Path) -> Vec<(String, String)> {
    KEPT.iter()
        .filter_map(|key| {
            let value = project_core::git::run(dir, &["config", "--get", key]).ok()?;
            Some((key.to_string(), value.trim().to_string()))
        })
        .filter(|(_, v)| !v.is_empty())
        .collect()
}

/// git in the checkout, hardened as for a fetch, with the settings in `keep`.
fn run(dir: &Path, keep: &[(String, String)], args: &[&str]) -> Result<String, String> {
    let mut all: Vec<String> = Vec::new();
    for (k, v) in keep {
        all.extend(["-c".to_string(), format!("{k}={v}")]);
    }
    all.extend(["-c".into(), "merge.autostash=false".into()]);
    all.extend(args.iter().map(|a| a.to_string()));
    fetch::in_checkout(dir, &all)
}

fn line(dir: &Path, keep: &[(String, String)], args: &[&str]) -> Result<String, String> {
    run(dir, keep, args).map(|t| t.trim().to_string())
}

/// Everything that must hold before anything is shown or moved.
fn incoming(dir: &Path, keep: &[(String, String)]) -> Result<Incoming, String> {
    // hooks in the configuration, links in the git folder, unknown extensions, partial and shallow clones
    fetch::checked(dir).map_err(|e| {
        e.replace("fetched", "updated")
            .replace("fetch it", "update it")
            .replace("git fetch", "git pull")
    })?;
    let branch = line(dir, keep, &["symbolic-ref", "--quiet", "--short", "HEAD"])
        .map_err(|_| "No branch is checked out here, so there is nothing to update.")?;
    let names = run(dir, keep, &["config", "--name-only", "--list"]).map_err(|_| NOT_READ)?;
    let runs_a_program = names.lines().any(|k| {
        let k = k.to_ascii_lowercase();
        (k.starts_with("filter.")
            && [".smudge", ".clean", ".process"]
                .iter()
                .any(|end| k.ends_with(end)))
            || k == "core.worktree"
    });
    if runs_a_program {
        return Err("This repository's git configuration names a program that runs on its files, or another folder for them, so the app does not update it. Use git pull in a terminal.".into());
    }
    // the branch's own upstream on origin, or else the branch of the same name there
    let merge = line(
        dir,
        keep,
        &["config", "--get", &format!("branch.{branch}.merge")],
    );
    let remote = line(
        dir,
        keep,
        &["config", "--get", &format!("branch.{branch}.remote")],
    );
    let name = match (remote.as_deref(), merge.as_deref()) {
        (Ok("origin"), Ok(m)) => m.strip_prefix("refs/heads/").unwrap_or(&branch).to_string(),
        _ => branch.clone(),
    };
    let from = format!("origin/{name}");
    let commit = |r: &str| line(dir, keep, &["rev-parse", "--verify", "--quiet", r]);
    let head = commit("HEAD^{commit}").map_err(|_| "This branch has no commit yet.")?;
    let target = commit(&format!("refs/remotes/{from}^{{commit}}"))
        .map_err(|_| format!("There is no {from} to update from."))?;
    let changed = run(
        dir,
        keep,
        &[
            "status",
            "--porcelain",
            "--untracked-files=no",
            "--ignore-submodules=all",
        ],
    )
    .map_err(|_| NOT_READ)?;
    if !changed.trim().is_empty() {
        return Err("This folder has uncommitted changes. Commit them or set them aside first. Nothing was changed.".into());
    }
    let range = format!("{head}..{target}");
    let ahead = line(
        dir,
        keep,
        &["rev-list", "--count", &format!("{target}..{head}")],
    )
    .map_err(|_| NOT_READ)?;
    let count: usize = line(dir, keep, &["rev-list", "--count", &range])
        .map_err(|_| NOT_READ)?
        .parse()
        .map_err(|_| NOT_READ)?;
    if ahead != "0" && count > 0 {
        return Err(format!("{branch} and {from} have both moved on, so this is not a fast-forward. Merge or rebase in a terminal."));
    }
    // a filter named by the incoming files, such as Git LFS, would be left out: the files would be written wrong
    let filtered = run(
        dir,
        keep,
        &[
            "grep",
            "-q",
            "-e",
            "filter=",
            &target,
            "--",
            ".gitattributes",
            "**/.gitattributes",
        ],
    )
    .is_ok();
    if filtered && count > 0 {
        return Err("This project uses a git filter, such as Git LFS, which the app does not run. Use git pull in a terminal.".into());
    }
    let subjects = run(
        dir,
        keep,
        &[
            "log",
            "--format=%h %s",
            &format!("--max-count={SHOWN}"),
            &range,
        ],
    )
    .map_err(|_| NOT_READ)?
    .lines()
    .map(|l| l.chars().filter(|c| !c.is_control()).take(200).collect())
    .collect();
    Ok(Incoming {
        branch,
        from,
        head,
        target,
        count,
        subjects,
    })
}

fn forward(
    dir: &Path,
    head: &str,
    target: &str,
    keep: &[(String, String)],
    busy: &dyn Fn(&Path) -> Result<(), String>,
) -> Result<usize, String> {
    let now = incoming(dir, keep)?;
    // only what the owner saw, also when something moved since
    if now.head != head || now.target != target {
        return Err("The branch or what comes from GitHub changed since it was shown. Nothing was changed: look again.".into());
    }
    if now.count == 0 {
        return Ok(0);
    }
    busy(dir)?;
    run(
        dir,
        keep,
        &[
            "merge",
            "--ff-only",
            "--no-autostash",
            "--no-overwrite-ignore",
            "--no-stat",
            "--quiet",
            &now.target,
        ],
    )
    .map_err(|_| "git would not update the folder, most likely because a file that git does not track is in the way. Run git pull --ff-only in a terminal to see which.")?;
    Ok(now.count)
}

#[cfg(test)]
#[path = "update_tests.rs"]
mod tests;
