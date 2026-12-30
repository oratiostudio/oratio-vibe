//! Bring one project's checked-out branch up to date with `origin`, only when the owner clicks. A fast-forward only.
//!
//! [`look`] reads what would come in. [`apply`] moves the branch and its files, and only if the branch and the commit are
//! still the ones that were shown. [`agents`] looks for coding agents at work there. Neither talks to the network: the window fetches first (`fetch.rs`).
//!
//! It never merges, rebases, stashes, resets or forces. It refuses uncommitted changes, a branch with its own commits, a
//! detached HEAD, a running coding agent, and a repository whose files or configuration would make git run a program.
//! The machine's git configuration is not read for the update itself; the few settings that decide how files are written
//! are read first and passed on, so that a checkout looks as `git pull` in a terminal would leave it.

use crate::{fetch, other_tools};
use project_core::sessions::{self, Place, Session};
use project_core::settings::{self, Saved};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use worktree_core::proc::Proc;

const SHOWN: usize = 30;
const NOT_READ: &str = "git could not read this folder, so nothing was changed.";
const BUSY: &str = "A coding agent is working in this folder, so it is not updated. Try again when it is done. Nothing was changed.";

/// Whether every agent could be looked for. An error: one is at work, or nothing could be told.
type Check<'a> = dyn Fn(&Path) -> Result<bool, String> + 'a;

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
    /// Not every coding agent could be looked for on this computer, so the owner has to.
    pub agents_unchecked: bool,
}

/// What the owner saw and confirmed.
#[derive(Deserialize, Clone, Debug)]
pub struct Shown {
    pub branch: String,
    pub from: String,
    pub head: String,
    pub target: String,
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

pub fn look(data: &Path, project: &str, check: &Check) -> Result<Incoming, String> {
    let dir = scanned(data, project)?;
    let mut found = incoming(&dir, &settings_of(&dir))?;
    // an agent at work is refused when the owner confirms; here only what cannot be looked for is said
    found.agents_unchecked = found.count > 0 && matches!(check(&dir), Ok(false));
    Ok(found)
}

pub fn apply(data: &Path, project: &str, shown: &Shown, check: &Check) -> Result<usize, String> {
    let dir = scanned(data, project)?;
    forward(&dir, shown, &settings_of(&dir), check)
}

/// Looks for coding agents at work in this checkout itself; those in other worktrees are not in the way.
pub fn agents(dir: &Path) -> Result<bool, String> {
    let repo = dir.to_string_lossy();
    let places = sessions::places(&repo);
    let listed = sessions::list();
    // not every computer lets the app read the process list
    let procs = worktree_core::proc::active(&[repo.into_owned()]).ok();
    working(dir, &places, &listed, procs.as_deref())
}

/// `listed`: the sessions of Claude Code, none when its command was not found, or why it could not list them. `procs`:
/// none when they cannot be read.
fn working(
    dir: &Path,
    places: &[Place],
    listed: &Result<Option<Vec<Session>>, String>,
    procs: Option<&[Proc]>,
) -> Result<bool, String> {
    let checkout = |cwd: &str| sessions::place(cwd, places).map(Place::folder);
    let Some(here) = checkout(&dir.to_string_lossy()) else {
        return Err("The app could not check who is working here, so nothing was changed.".into());
    };
    let is_here = |cwd: &str| checkout(cwd) == Some(here);
    // a list that failed counts as none, and leaves the check incomplete
    let failed = listed.is_err();
    let listed = listed.as_ref().ok().and_then(Option::as_deref);
    let session = listed.unwrap_or_default().iter().any(|s| is_here(&s.cwd));
    // without the list of sessions, Claude Code is looked for among the processes too
    let process = procs
        .unwrap_or_default()
        .iter()
        .any(|p| other_tools::is_agent(p, listed.is_none()) && is_here(&p.cwd));
    if session || process {
        return Err(BUSY.into());
    }
    Ok(procs.is_some() && !failed)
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
fn run(dir: &Path, keep: &[(String, String)], args: &[&str]) -> Result<String, bool> {
    let mut all: Vec<String> = Vec::new();
    for (k, v) in keep {
        all.extend(["-c".to_string(), format!("{k}={v}")]);
    }
    // the last two would run the program that `gpg.program` names
    for set in [
        "merge.autostash=false",
        "log.showSignature=false",
        "merge.verifySignatures=false",
    ] {
        all.extend(["-c".into(), set.into()]);
    }
    all.extend(args.iter().map(|a| a.to_string()));
    fetch::in_checkout(dir, &all)
}

fn line(dir: &Path, keep: &[(String, String)], args: &[&str]) -> Result<String, String> {
    run(dir, keep, args)
        .map(|t| t.trim().to_string())
        .map_err(|_| NOT_READ.into())
}

/// Why the merge itself did not happen.
fn stopped(timed_out: bool) -> &'static str {
    if timed_out {
        "The pull took too long and was stopped, so the folder may be partly updated. Run git status there before you go on."
    } else {
        "git would not update the folder. Something is in the way, such as a file that git does not track, a lock file or an unfinished merge. Run git pull --ff-only in a terminal to see which."
    }
}

/// Whether a `.gitattributes` of this commit names a filter. Anything that cannot be read is an error, not a no.
fn names_a_filter(dir: &Path, keep: &[(String, String)], commit: &str) -> Result<bool, String> {
    // the whole tree, also when `dir` is below the top: the merge writes all of it
    let list = ["ls-tree", "-r", "-z", "--full-tree", "--name-only", commit];
    let files = run(dir, keep, &list).map_err(|_| NOT_READ)?;
    for file in files.split('\0') {
        let name = file.rsplit('/').next().unwrap_or_default();
        if name.eq_ignore_ascii_case(".gitattributes") {
            let text = run(
                dir,
                keep,
                &["cat-file", "blob", &format!("{commit}:{file}")],
            )
            .map_err(|_| NOT_READ)?;
            if text.contains("filter=") {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Everything that must hold before anything is shown or moved.
fn incoming(dir: &Path, keep: &[(String, String)]) -> Result<Incoming, String> {
    // hooks in the configuration, links in the git folder, unknown extensions, partial and shallow clones
    fetch::checked(dir, &fetch::PULL)?;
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
            // a worktree's own configuration, which the check above does not list
            || k.starts_with("hook.")
    });
    if runs_a_program {
        return Err("This repository's git configuration names a program or hooks that would run, or another folder for its files, so the app does not update it. Use git pull in a terminal.".into());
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
    if count > 0 && names_a_filter(dir, keep, &target)? {
        return Err("This project uses a git filter, such as Git LFS, which the app does not run. Use git pull in a terminal.".into());
    }
    let subjects = run(
        dir,
        keep,
        &[
            "log",
            "--no-show-signature",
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
        agents_unchecked: false,
    })
}

fn forward(
    dir: &Path,
    shown: &Shown,
    keep: &[(String, String)],
    check: &Check,
) -> Result<usize, String> {
    // first, because it takes a while: what was shown is compared right before the merge
    check(dir)?;
    let now = incoming(dir, keep)?;
    // only what the owner saw, also when something moved since
    let same = [
        (&now.branch, &shown.branch),
        (&now.from, &shown.from),
        (&now.head, &shown.head),
        (&now.target, &shown.target),
    ];
    if same.iter().any(|(now, then)| now != then) {
        return Err("The branch or what comes from GitHub changed since it was shown. Nothing was changed: look again.".into());
    }
    if now.count == 0 {
        return Ok(0);
    }
    run(
        dir,
        keep,
        &[
            "merge",
            "--ff-only",
            "--no-autostash",
            "--no-overwrite-ignore",
            "--no-verify-signatures",
            "--no-stat",
            "--quiet",
            &now.target,
        ],
    )
    .map_err(stopped)?;
    Ok(now.count)
}

#[cfg(test)]
#[path = "update_tests.rs"]
mod tests;
