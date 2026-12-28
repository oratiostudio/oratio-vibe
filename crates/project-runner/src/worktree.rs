//! The runner's own clone of an enabled repository (one per job), a worktree and `queue/` branch per
//! attempt, and cleanup after the merge (`docs/specs/lead-runner.md`, phase C3).
//!
//! **This is the only place the runner runs git commands that write, and only in repositories it made itself**,
//! under the app's data folder. It is never given the path of a checkout the owner works in. The one write that
//! reaches GitHub from here is the push of a job's own `queue/` branch, never forced (phase C4).
//!
//! Code from a repository must not run while the runner handles it:
//! - every git call made here ignores the system and global configuration (so no filter, hook path, URL
//!   rewrite or credential helper of the machine applies; Git LFS files stay pointers) and every `GIT_*`
//!   variable;
//! - hooks and fsmonitor are switched off on each call, and the clone is made without hook templates;
//! - the clone's configuration, attributes and hooks are sealed when it is made and compared before every
//!   later use. On any difference nothing more is run there. The seal is a file beside the clone: an agent
//!   that is not contained runs as the same user and could rewrite both.
//! - the commit-graph is never read, and every object is hashed again (`git fsck`) before a push;
//! - submodules are never initialised, and nothing is copied into a worktree (no `.env`);
//! - git older than 2.41 is refused, both the one run here and the one `worktree_core` runs: `worktree_core`
//!   lists refs with `%(ahead-behind)`;
//! - the files by which git finds a worktree are accepted only in the exact form git writes them, and a clone
//!   whose git folder holds a link or anything git would not recognise is not used;
//! - `worktree_core` runs `git status` in every worktree of a clone, so before any call to it every registered
//!   worktree is checked and no program may be running in one. A clone belongs to one job, so no other job's
//!   agent works in it.
//!
//! Removal goes through `worktree_core::actions`, which proves safety again itself and switches hooks off,
//! but reads the machine's global configuration. Nothing is forced.

use crate::adapter::process;
use crate::credentials::Token;
use crate::settings::Enabled;
use crate::state::State;
use crate::store::Job;
use project_core::queue::branch_words;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use worktree_core::actions;
use worktree_core::{git, proc};

const PREFIX: &str = "queue/";
const CLONE_TIME: Duration = Duration::from_secs(600);
const GIT_TIME: Duration = Duration::from_secs(300);
/// The first git with `%(ahead-behind)`, which `worktree-core` needs. It also honours `GIT_CONFIG_GLOBAL` (2.32).
const MIN_GIT: (u32, u32) = (2, 41);
/// The most that is read of a file that only names a folder.
const SMALL: u64 = 4096;
const NULL_DEVICE: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };
/// Files of the clone's git folder that can change what a git command does there.
const SEALED: &[&str] = &[
    "config",
    "config.worktree",
    "commondir",
    "shallow",
    "info/attributes",
    "info/grafts",
    "objects/info/alternates",
];

/// Why nothing, or nothing more, was done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused(pub String);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Refused {}

fn refuse<T>(why: impl Into<String>) -> Result<T, Refused> {
    Err(Refused(why.into()))
}

/// A worktree made for one attempt of a job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobWorktree {
    /// The runner's clone for this job.
    pub clone: PathBuf,
    pub path: PathBuf,
    pub branch: String,
    /// The default branch it started from, and that commit.
    pub default_branch: String,
    pub base: String,
}

/// What cleanup did with one of a job's branches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cleaned {
    pub branch: String,
    /// No worktree is left for it.
    pub worktree_removed: bool,
    pub branch_removed: bool,
    /// Why something was left, in `worktree-core`'s words where it refused.
    pub kept: Option<String>,
    /// Commands that restore what was removed.
    pub undo: Vec<String>,
}

/// Where the clone comes from. Outside tests only [`Origin::github`] exists.
pub(crate) struct Origin {
    pub(crate) url: String,
    pub(crate) protocol: &'static str,
    /// What signs in the commands that talk to the remote (clone, fetch, ls-remote, push), and no other.
    pub(crate) auth: Vec<(&'static str, String)>,
}

impl Origin {
    pub(crate) fn github(repository: &str, token: &Token) -> Origin {
        Origin {
            url: format!("https://github.com/{repository}.git"),
            protocol: "https",
            auth: github_auth(token),
        }
    }
}

/// [`run_bytes`] for a command that talks to the remote.
fn remote(dir: &Path, origin: &Origin, args: &[&str], limit: Duration) -> Result<Vec<u8>, Refused> {
    let auth: Vec<(&str, &str)> = origin.auth.iter().map(|(k, v)| (*k, v.as_str())).collect();
    run_env(dir, origin.protocol, args, limit, &auth)
}

/// Is `name` the slug of one of this job's attempts?
pub(crate) fn is_of_job(name: &str, job: i64) -> bool {
    name.rsplit_once('-')
        .and_then(|(words, tag)| Some((words, tag.strip_prefix(&format!("j{job}a"))?)))
        .is_some_and(|(words, attempt)| {
            !attempt.is_empty()
                && attempt.bytes().all(|b| b.is_ascii_digit())
                && !words.is_empty()
                && words
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}

/// The path as git spells it: resolved, forward slashes, no Windows verbatim prefix.
fn shown(p: &Path) -> String {
    git::norm_path(p)
}

fn command(dir: &Path, protocol: &str) -> Result<Command, Refused> {
    let bin = project_core::git::find_bin("git")
        .filter(|p| p.is_absolute())
        .ok_or_else(|| Refused("git was not found".into()))?;
    let mut c = Command::new(bin);
    for (k, _) in std::env::vars_os() {
        if k.to_string_lossy().to_ascii_uppercase().starts_with("GIT_") {
            c.env_remove(k);
        }
    }
    let hooks = format!("core.hooksPath={NULL_DEVICE}");
    let attributes = format!("core.attributesFile={NULL_DEVICE}");
    c.arg("-C").arg(shown(dir));
    for setting in [
        hooks.as_str(),
        attributes.as_str(),
        "core.fsmonitor=false",
        "core.pager=cat",
        "credential.helper=",
        "gc.auto=0",
        "maintenance.auto=false",
        "submodule.recurse=false",
        // an unsealed cache that can name another tree for a commit than the commit itself does
        "core.commitGraph=false",
        // a fetch must not write origin/HEAD
        "remote.origin.followRemoteHEAD=never",
    ] {
        c.args(["-c", setting]);
    }
    c.env("GIT_CONFIG_GLOBAL", NULL_DEVICE)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_ATTR_NOSYSTEM", "1")
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ALLOW_PROTOCOL", protocol)
        .env("LC_ALL", "C");
    git::hide_window(&mut c);
    Ok(c)
}

/// Run git with a time limit; standard output on success.
fn run(dir: &Path, protocol: &str, args: &[&str], limit: Duration) -> Result<String, Refused> {
    run_bytes(dir, protocol, args, limit).map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// [`run`], byte for byte: a path need not be UTF-8.
fn run_bytes(
    dir: &Path,
    protocol: &str,
    args: &[&str],
    limit: Duration,
) -> Result<Vec<u8>, Refused> {
    run_env(dir, protocol, args, limit, &[])
}

/// [`run_bytes`] with more in git's environment, which is where a secret goes: never in an argument.
fn run_env(
    dir: &Path,
    protocol: &str,
    args: &[&str],
    limit: Duration,
    env: &[(&str, &str)],
) -> Result<Vec<u8>, Refused> {
    let name = args.first().copied().unwrap_or_default();
    let fail = |why: String| Refused(format!("git {name}: {why}"));
    let mut command = command(dir, protocol)?;
    command
        .args(args)
        .envs(env.iter().copied())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // git starts helpers of its own, which a time limit has to end too.
    process::prepare(&mut command);
    let mut child = command.spawn().map_err(|e| fail(e.to_string()))?;
    let mut tree = match process::Tree::of(&child) {
        Ok(tree) => tree,
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(fail(e.to_string()));
        }
    };
    fn drain(mut r: impl Read + Send + 'static) -> std::thread::JoinHandle<Vec<u8>> {
        std::thread::spawn(move || {
            let mut b = Vec::new();
            let _ = r.read_to_end(&mut b);
            b
        })
    }
    let out = drain(child.stdout.take().expect("piped"));
    let err = drain(child.stderr.take().expect("piped"));
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if start.elapsed() < limit => std::thread::sleep(Duration::from_millis(20)),
            other => {
                tree.kill();
                let _ = child.kill();
                let _ = child.wait();
                return Err(fail(match other {
                    Err(e) => e.to_string(),
                    _ => "timed out".into(),
                }));
            }
        }
    };
    let (out, err) = (
        out.join().unwrap_or_default(),
        err.join().unwrap_or_default(),
    );
    if status.success() {
        Ok(out)
    } else {
        let err = String::from_utf8_lossy(&err);
        Err(fail(err.trim().lines().next().unwrap_or("failed").into()))
    }
}

/// The major and minor number in the answer of `git version`.
fn git_version(answer: &str) -> Option<(u32, u32)> {
    let mut parts = answer.trim().strip_prefix("git version ")?.split('.');
    Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

fn new_enough(answer: &str) -> Result<(), Refused> {
    if git_version(answer).is_some_and(|v| v >= MIN_GIT) {
        Ok(())
    } else {
        refuse(format!(
            "git {}.{} or newer is needed",
            MIN_GIT.0, MIN_GIT.1
        ))
    }
}

/// The git run here, and the one `worktree-core` runs: it takes `git` from `PATH` itself.
fn git_is_new_enough(data_dir: &Path, protocol: &str) -> Result<(), Refused> {
    new_enough(&run(data_dir, protocol, &["version"], GIT_TIME)?)?;
    let mut theirs = Command::new("git");
    theirs.arg("version").stdin(Stdio::null());
    git::hide_window(&mut theirs);
    let out = theirs
        .output()
        .map_err(|e| Refused(format!("git was not found: {e}")))?;
    new_enough(&String::from_utf8_lossy(&out.stdout))
}

/// The text of a small plain file. Never a link, a pipe or a device, which could block or never end.
fn read_small(path: &Path) -> Option<String> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > SMALL {
        return None;
    }
    let mut text = String::new();
    fs::File::open(path)
        .ok()?
        .take(SMALL)
        .read_to_string(&mut text)
        .ok()?;
    Some(text)
}

/// The one line of a file git reads to find a folder. git drops only CR and LF from its end (from `gitdir`
/// any white space) and stops at a NUL, so nothing but one line end is accepted: a space or a second line
/// would be a different path to git than to a looser reader.
fn one_line(path: &Path) -> Option<String> {
    let text = read_small(path)?;
    let line = text.strip_suffix('\n').unwrap_or(&text);
    let line = line.strip_suffix('\r').unwrap_or(line);
    let plain = !line.chars().any(char::is_control) && line.trim_end() == line;
    (plain && !line.is_empty()).then(|| line.to_string())
}

/// The clone's git folder is one git recognises, with no link in it. git would otherwise look for a repository
/// further up, which may be one the owner works in, or write through the link.
fn plain_git_dir(clone: &Path) -> Result<(), Refused> {
    let dot_git = clone.join(".git");
    let bad = |at: &Path| {
        Refused(format!(
            "the clone's git folder is not as git made it ({})",
            at.display()
        ))
    };
    let head = dot_git.join("HEAD");
    let known = one_line(&head).is_some_and(|h| {
        h.starts_with("ref: refs/")
            || (matches!(h.len(), 40 | 64) && h.bytes().all(|b| b.is_ascii_hexdigit()))
    });
    if !known {
        return Err(bad(&head));
    }
    for name in ["objects", "refs"] {
        real_folder(&dot_git.join(name)).map_err(|_| bad(&dot_git.join(name)))?;
    }
    let mut folders = vec![dot_git];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).map_err(|_| bad(&folder))? {
            let path = entry.map_err(|_| bad(&folder))?.path();
            let kind = fs::symlink_metadata(&path)
                .map_err(|_| bad(&path))?
                .file_type();
            if kind.is_dir() {
                real_folder(&path).map_err(|_| bad(&path))?;
                folders.push(path);
            } else if !kind.is_file() {
                return Err(bad(&path));
            }
        }
    }
    Ok(())
}

/// The record `admin` under `.git/worktrees` is the one git made for the worktree of the same name in `trees`,
/// and it leads back to the clone's git folder.
fn own_record(admin: &Path, trees: &Path) -> bool {
    let common = one_line(&admin.join("commondir"));
    let back = one_line(&admin.join("gitdir"));
    let Some(path) = back.as_deref().and_then(|b| b.strip_suffix("/.git")) else {
        return false;
    };
    let path = Path::new(path);
    common.as_deref() == Some("../..")
        && path.is_absolute()
        && path.file_name() == admin.file_name()
        && path.parent().is_some_and(|p| shown(p) == shown(trees))
}

/// A path as git stored it. `None` where the bytes cannot be a path here.
fn path_of(bytes: &[u8]) -> Option<PathBuf> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        Some(PathBuf::from(std::ffi::OsStr::from_bytes(bytes)))
    }
    #[cfg(not(unix))]
    {
        std::str::from_utf8(bytes).ok().map(PathBuf::from)
    }
}

/// A folder of the runner's: made if missing, refused if it is a link or not a folder.
fn folder(parent: &Path, name: &str) -> Result<PathBuf, Refused> {
    let p = parent.join(name);
    match fs::create_dir(&p) {
        Err(e) if e.kind() != ErrorKind::AlreadyExists => {
            return refuse(format!("cannot create {}: {e}", p.display()))
        }
        _ => {}
    }
    real_folder(&p)?;
    Ok(p)
}

/// Not a symlink, and on Windows not a junction either: the folder resolves to where its parent says it is.
fn real_folder(p: &Path) -> Result<(), Refused> {
    let meta = fs::symlink_metadata(p)
        .map_err(|e| Refused(format!("cannot read {}: {e}", p.display())))?;
    let in_place = !cfg!(windows)
        || match (p.parent(), p.file_name()) {
            (Some(parent), Some(name)) => {
                shown(p).eq_ignore_ascii_case(&shown(&PathBuf::from(shown(parent)).join(name)))
            }
            _ => false,
        };
    if meta.file_type().is_dir() && in_place {
        Ok(())
    } else {
        refuse(format!("{} is a link or not a folder", p.display()))
    }
}

fn exists(p: &Path) -> Result<bool, Refused> {
    match fs::symlink_metadata(p) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => refuse(format!("cannot read {}: {e}", p.display())),
    }
}

/// The runner's folder `data_dir/<top>/<owner>/<name>`.
fn place(data_dir: &Path, top: &str, repository: &str) -> Result<PathBuf, Refused> {
    if !data_dir.is_absolute() || data_dir.to_str().is_none() {
        return refuse("the app data folder is not an absolute UTF-8 path");
    }
    let parts = repository
        .split_once('/')
        .filter(|_| crate::settings::repository(repository).as_deref() == Some(repository));
    // Windows drops a trailing dot, which would give two repositories one folder.
    let Some((owner, name)) = parts.filter(|(_, n)| !n.ends_with('.')) else {
        return refuse("the repository name cannot be used as a folder name");
    };
    fs::create_dir_all(data_dir)
        .map_err(|e| Refused(format!("cannot create the app data folder: {e}")))?;
    let data = PathBuf::from(shown(data_dir));
    folder(&folder(&folder(&data, top)?, owner)?, name)
}

/// A hash of everything in the clone that steers a git command.
fn fingerprint(clone: &Path) -> Result<String, Refused> {
    let dot_git = clone.join(".git");
    real_folder(clone)?;
    real_folder(&dot_git)?;
    let mut h = Sha256::new();
    let mut add = |name: &str, path: &Path| -> Result<(), Refused> {
        h.update((name.len() as u64).to_le_bytes());
        h.update(name.as_bytes());
        match fs::symlink_metadata(path) {
            Err(e) if e.kind() == ErrorKind::NotFound => h.update([0]),
            Ok(m) if m.is_file() && m.len() <= 1 << 20 => {
                let bytes = fs::read(path)
                    .map_err(|e| Refused(format!("cannot read the clone's {name}: {e}")))?;
                h.update([1]);
                h.update((bytes.len() as u64).to_le_bytes());
                h.update(&bytes);
            }
            _ => return refuse(format!("the clone's {name} is not a plain file")),
        }
        Ok(())
    };
    for name in SEALED {
        add(name, &dot_git.join(name))?;
    }
    let hooks = dot_git.join("hooks");
    if exists(&hooks)? {
        real_folder(&hooks)?;
        let mut names = fs::read_dir(&hooks)
            .and_then(|d| {
                d.map(|e| e.map(|e| e.file_name()))
                    .collect::<std::io::Result<Vec<_>>>()
            })
            .map_err(|e| Refused(format!("cannot read the clone's hooks: {e}")))?;
        names.sort();
        for n in names {
            add(&format!("hooks/{n:?}"), &hooks.join(&n))?;
        }
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// The runner's clone, its seal checked. No git command runs in it before this.
fn open_clone(dir: &Path, name: &str) -> Result<PathBuf, Refused> {
    let clone = dir.join(name);
    let seal = read_small(&dir.join(format!("{name}~seal")))
        .ok_or_else(|| Refused("the runner's clone has no readable seal".into()))?;
    if fingerprint(&clone)? != seal {
        return refuse(
            "the clone's configuration or hooks changed since it was made; nothing more is run in it",
        );
    }
    plain_git_dir(&clone)?;
    Ok(clone)
}

fn make_clone(dir: &Path, name: &str, origin: &Origin) -> Result<PathBuf, Refused> {
    let clone = dir.join(name);
    if exists(&clone)? {
        return open_clone(dir, name);
    }
    // A name of its own for every try: what an interrupted one left never blocks the next.
    static TRY: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    let new = format!(
        "{name}~new-{}-{nanos}-{}",
        std::process::id(),
        TRY.fetch_add(1, Ordering::Relaxed)
    );
    let tmp = dir.join(&new);
    if exists(&tmp)? {
        return refuse(format!("{} is left from an earlier try", tmp.display()));
    }
    let made = remote(
        dir,
        origin,
        &[
            "clone",
            "--quiet",
            "--no-checkout",
            "--template=",
            "--config",
            "core.autocrlf=false",
            "--config",
            "core.longpaths=true",
            "--",
            &origin.url,
            &new,
        ],
        CLONE_TIME,
    )
    .and_then(|_| {
        // The seal is written first, so a clone is never in place without one.
        fs::write(dir.join(format!("{name}~seal")), fingerprint(&tmp)?)
            .map_err(|e| Refused(format!("cannot seal the clone: {e}")))?;
        fs::rename(&tmp, &clone).map_err(|e| Refused(format!("cannot place the clone: {e}")))
    });
    if made.is_err() {
        // Only what this call made, which nothing else has used.
        let _ = fs::remove_dir_all(&tmp);
    }
    made.map(|_| clone)
}

/// Fetch, and return the default branch and its commit. Nothing is pruned and no HEAD is moved: the clone's
/// HEAD and `origin/HEAD` stay as `git clone` wrote them. `worktree-core` proves against the branch that
/// `origin/HEAD` names, so unless the remote still names the same one, nothing more is done. A ref left of a
/// deleted branch proves nothing by itself: removal compares with the default branch, fetched just now, and
/// otherwise asks GitHub.
fn update(clone: &Path, origin: &Origin) -> Result<(String, String), Refused> {
    let git = |args: &[&str]| run(clone, origin.protocol, args, GIT_TIME);
    let fetch = [
        "fetch",
        "--quiet",
        "--no-prune",
        "--no-tags",
        "--no-recurse-submodules",
        "origin",
    ];
    remote(clone, origin, &fetch, GIT_TIME)?;
    let symref = ["ls-remote", "--symref", "origin", "HEAD"];
    let heads = remote(clone, origin, &symref, GIT_TIME)?;
    let heads = String::from_utf8_lossy(&heads);
    let default = heads
        .lines()
        .filter_map(|l| l.strip_suffix("\tHEAD"))
        .find_map(|l| l.strip_prefix("ref: refs/heads/"))
        .ok_or_else(|| Refused("the remote's default branch is unknown".into()))?
        .to_string();
    let tracked = format!("refs/remotes/origin/{default}");
    let known = git(&["symbolic-ref", "refs/remotes/origin/HEAD"])
        .map_err(|_| Refused("the clone's default branch is unknown".into()))?;
    if known.trim() != tracked {
        return refuse(format!(
            "the default branch is now {default}, not the one the clone was made with"
        ));
    }
    let commit = git(&["rev-parse", "--verify", &format!("{tracked}^{{commit}}")])?
        .trim()
        .to_string();
    Ok((default, commit))
}

fn has_ref(clone: &Path, origin: &Origin, name: &str) -> Result<bool, Refused> {
    let out = run(
        clone,
        origin.protocol,
        &["for-each-ref", "--format=%(refname)", name],
        GIT_TIME,
    )?;
    Ok(out.lines().any(|l| l == name))
}

/// One clone per job, so that no other job's agent ever works in it.
fn clone_name(job: i64) -> String {
    format!("j{job}")
}

/// A fresh worktree on a new `queue/` branch from the up to date default branch, for the job's current
/// attempt. `item_text` only chooses the branch's words ([`branch_words`]): it is the scan's text of the item, so
/// that the branch holds that item, and the caller checks it against the approval.
pub fn create(
    enabled: &Enabled,
    data_dir: &Path,
    job: &Job,
    item_text: &str,
    token: &Token,
) -> Result<JobWorktree, Refused> {
    let origin = Origin::github(&job.repository, token);
    create_from(enabled, data_dir, job, item_text, &origin)
}

pub(crate) fn create_from(
    enabled: &Enabled,
    data_dir: &Path,
    job: &Job,
    item_text: &str,
    origin: &Origin,
) -> Result<JobWorktree, Refused> {
    if !enabled.allows(&job.repository) {
        return refuse("the repository is not on the runner's list");
    }
    if job.state != State::Launching || job.id <= 0 || job.attempts == 0 {
        return refuse("a worktree is made only for a job that is launching");
    }
    git_is_new_enough(data_dir, origin.protocol)?;
    let (slug, branch) = attempt_names(job, item_text)?;

    let clones = place(data_dir, "runner-clones", &job.repository)?;
    let path = place(data_dir, "runner-worktrees", &job.repository)?.join(&slug);
    if exists(&path)? {
        return refuse(format!("{} already exists", path.display()));
    }
    let clone = make_clone(&clones, &clone_name(job.id), origin)?;
    let (default_branch, base) = update(&clone, origin)?;
    for r in [
        format!("refs/heads/{branch}"),
        format!("refs/remotes/origin/{branch}"),
    ] {
        if has_ref(&clone, origin, &r)? {
            return refuse(format!("the branch {branch} already exists"));
        }
    }
    // --no-track keeps the clone's configuration as sealed.
    run(
        &clone,
        origin.protocol,
        &[
            "worktree",
            "add",
            "--quiet",
            "--no-track",
            "-b",
            &branch,
            "--",
            &shown(&path),
            &base,
        ],
        CLONE_TIME,
    )?;
    Ok(JobWorktree {
        clone,
        path,
        branch,
        default_branch,
        base,
    })
}

/// The commit identity the runner uses for what an agent left uncommitted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    pub name: String,
    pub email: String,
}

fn base64(bytes: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i as u32));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(T[(n >> (18 - 6 * i) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// What makes a git command that talks to GitHub use the runner's token and nothing else. In the environment, scoped to
/// github.com, and never followed to another host.
fn github_auth(token: &Token) -> Vec<(&'static str, String)> {
    let basic = base64(format!("x-access-token:{}", token.expose()).as_bytes());
    vec![
        ("GIT_CONFIG_COUNT", "2".into()),
        (
            "GIT_CONFIG_KEY_0",
            "http.https://github.com/.extraHeader".into(),
        ),
        (
            "GIT_CONFIG_VALUE_0",
            format!("Authorization: Basic {basic}"),
        ),
        ("GIT_CONFIG_KEY_1", "http.followRedirects".into()),
        ("GIT_CONFIG_VALUE_1", "false".into()),
    ]
}

/// No repository inside the worktree: git would go into it and obey its configuration.
fn no_nested_repository(worktree: &Path) -> Result<(), Refused> {
    let unreadable = |e: std::io::Error| Refused(format!("cannot read the job's worktree: {e}"));
    let mut folders = vec![worktree.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).map_err(unreadable)? {
            let entry = entry.map_err(unreadable)?;
            if entry.file_name().eq_ignore_ascii_case(".git") {
                if folder != worktree {
                    return refuse("there is another repository inside the job's worktree");
                }
            } else if entry.file_type().map_err(unreadable)?.is_dir() {
                folders.push(entry.path());
            }
        }
    }
    Ok(())
}

/// The names of a job's worktree and branch for its current attempt.
fn attempt_names(job: &Job, item_text: &str) -> Result<(String, String), Refused> {
    let words = branch_words(item_text);
    let slug = format!("{words}-j{}a{}", job.id, job.attempts);
    let branch = format!("{PREFIX}{slug}");
    Ok((slug, branch))
}

/// The worktree [`create`] made for the job's current attempt, for a further agent turn.
pub(crate) fn resume_from(
    enabled: &Enabled,
    data_dir: &Path,
    job: &Job,
    item_text: &str,
    origin: &Origin,
) -> Result<JobWorktree, Refused> {
    if !enabled.allows(&job.repository) {
        return refuse("the repository is not on the runner's list");
    }
    if job.state != State::Building || job.id <= 0 || job.attempts == 0 {
        return refuse("a further turn needs a job that is building");
    }
    git_is_new_enough(data_dir, origin.protocol)?;
    let (mut slug, mut branch) = attempt_names(job, item_text)?;
    let clones = place(data_dir, "runner-clones", &job.repository)?;
    let trees = place(data_dir, "runner-worktrees", &job.repository)?;
    if !trees.join(&slug).exists() {
        // a version before took other words of the item: the attempt's only worktree is the one
        let tag = format!("-j{}a{}", job.id, job.attempts);
        let names = std::fs::read_dir(&trees).into_iter().flatten().flatten();
        let names = names.filter_map(|e| e.file_name().into_string().ok());
        let mut made = names.filter(|n| n.ends_with(&tag) && is_of_job(n, job.id));
        if let (Some(name), None) = (made.next(), made.next()) {
            branch = format!("{PREFIX}{name}");
            slug = name;
        }
    }
    let path = trees.join(&slug);
    let clone = open_clone(&clones, &clone_name(job.id))?;
    check_worktree(&clone, &path, origin)?;
    let (default_branch, head) = update(&clone, origin)?;
    let base = run(
        &clone,
        origin.protocol,
        &["merge-base", &head, &format!("refs/heads/{branch}")],
        GIT_TIME,
    )?
    .trim()
    .to_string();
    Ok(JobWorktree {
        clone,
        path,
        branch,
        default_branch,
        base,
    })
}

/// Commits what the agent left in the job's worktree and pushes the job's `queue/` branch: that one branch,
/// never forced. Returns the commit that was pushed.
pub(crate) fn publish_from(
    enabled: &Enabled,
    data_dir: &Path,
    job: &Job,
    worktree: &JobWorktree,
    identity: &Identity,
    origin: &Origin,
) -> Result<String, Refused> {
    if !enabled.allows(&job.repository) {
        return refuse("the repository is not on the runner's list");
    }
    let ours = worktree
        .branch
        .strip_prefix(PREFIX)
        .is_some_and(|slug| is_of_job(slug, job.id));
    if job.state != State::Building || !ours || worktree.branch == worktree.default_branch {
        return refuse("only a building job's own queue/ branch is pushed");
    }
    git_is_new_enough(data_dir, origin.protocol)?;
    let clones = place(data_dir, "runner-clones", &job.repository)?;
    let clone = open_clone(&clones, &clone_name(job.id))?;
    let path = &worktree.path;
    check_worktree(&clone, path, origin)?;
    no_nested_repository(path)?;
    let git = |args: &[&str]| run(path, origin.protocol, args, GIT_TIME);
    let full = format!("refs/heads/{}", worktree.branch);
    if git(&["symbolic-ref", "HEAD"])?.trim() != full {
        return refuse("the worktree is no longer on the job's branch");
    }
    let go_on = || match crate::supervise::halted(data_dir, &job.repository) {
        true => refuse("stopped or turned off, so nothing is written"),
        false => Ok(()),
    };
    let changed = git(&["status", "--porcelain", "--ignore-submodules=all"])?;
    if !changed.is_empty() {
        go_on()?;
        git(&["add", "--all"])?;
        let name = format!("user.name={}", identity.name);
        let email = format!("user.email={}", identity.email);
        let message = format!("Queue job {}", job.id);
        git(&[
            "-c",
            &name,
            "-c",
            &email,
            "-c",
            "commit.gpgsign=false",
            "commit",
            "--quiet",
            "-m",
            &message,
        ])?;
    }
    no_submodule(path, origin)?;
    let head = git(&["rev-parse", "--verify", "HEAD"])?.trim().to_string();
    if head == worktree.base {
        return refuse("the agent changed nothing");
    }
    git(&["merge-base", "--is-ancestor", &worktree.base, &head])
        .map_err(|_| Refused("the branch no longer descends from the default branch".into()))?;
    // The agent can write the clone's objects, and git does not hash what it reads: a changed one could hide
    // a change from the comparison below.
    let fsck = [
        "fsck",
        "--full",
        "--no-dangling",
        "--no-progress",
        "--no-reflogs",
    ];
    run(path, origin.protocol, &fsck, CLONE_TIME)?;
    let files = run_bytes(
        path,
        origin.protocol,
        &[
            "diff",
            "--name-only",
            "--no-renames",
            "-z",
            &worktree.base,
            &head,
        ],
        GIT_TIME,
    )?;
    // CI would run these with the repository's secrets before anyone reviewed them.
    let workflows = files.split(|b| *b == 0).any(changes_ci);
    if workflows {
        return refuse("the branch changes CI workflows, which only the owner may push");
    }
    let refspec = format!("{head}:{full}");
    let push = ["push", "--quiet", "--", &origin.url, &refspec];
    // The checks above can take long.
    go_on()?;
    remote(&clone, origin, &push, CLONE_TIME)?;
    Ok(head)
}

/// Whether a changed path is a CI workflow or action, or stands where their folders do, as a link would.
fn changes_ci(path: &[u8]) -> bool {
    let path = path.to_ascii_lowercase();
    matches!(
        path.as_slice(),
        b".github" | b".github/workflows" | b".github/actions"
    ) || path.starts_with(b".github/workflows/")
        || path.starts_with(b".github/actions/")
}

/// Whether no program is running in any of the job's worktrees. `false` when that cannot be told.
pub fn quiet(data_dir: &Path, job: &Job) -> bool {
    let Ok(trees) = place(data_dir, "runner-worktrees", &job.repository) else {
        return false;
    };
    let Ok(entries) = fs::read_dir(&trees) else {
        return false;
    };
    let folders: Vec<String> = entries
        .filter_map(Result::ok)
        .filter(|e| is_of_job(&e.file_name().to_string_lossy(), job.id))
        .map(|e| shown(&e.path()))
        .collect();
    folders.is_empty()
        || proc::active(&folders).is_ok_and(|running| proc::available() && running.is_empty())
}

/// The worktree's `.git` still leads to the clone and back, and no repository is checked out inside it. A
/// `.git` that was replaced would bring its own configuration to the next git command.
fn check_worktree(clone: &Path, path: &Path, origin: &Origin) -> Result<(), Refused> {
    let bad = || {
        Refused(format!(
            "{} is no longer a plain worktree of the runner's clone",
            path.display()
        ))
    };
    real_folder(path)?;
    let dot_git = path.join(".git");
    if !fs::symlink_metadata(&dot_git).map_err(|_| bad())?.is_file() {
        return Err(bad());
    }
    let line = one_line(&dot_git).ok_or_else(bad)?;
    let admin = Path::new(line.strip_prefix("gitdir: ").ok_or_else(bad)?);
    let (Some(trees), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(bad());
    };
    // Nothing is read from where it points before that is known to be this worktree's record in the clone.
    let records = shown(&clone.join(".git").join("worktrees"));
    let expected = format!("{records}/{}", name.to_string_lossy());
    if !admin.is_absolute() || shown(admin) != expected || !own_record(admin, trees) {
        return Err(bad());
    }
    no_submodule(path, origin)
}

/// git status goes into a checked out submodule and obeys its configuration.
fn no_submodule(path: &Path, origin: &Origin) -> Result<(), Refused> {
    let unreadable = || Refused(format!("{} has an unreadable index", path.display()));
    let index = run_bytes(path, origin.protocol, &["ls-files", "-s", "-z"], GIT_TIME)?;
    for entry in index
        .split(|b| *b == 0)
        .filter(|e| e.starts_with(b"160000 "))
    {
        let tab = entry
            .iter()
            .position(|b| *b == b'\t')
            .ok_or_else(unreadable)?;
        let sub = path_of(&entry[tab + 1..]).ok_or_else(unreadable)?;
        if exists(&path.join(sub).join(".git"))? {
            return refuse(format!("{} has a checked out submodule", path.display()));
        }
    }
    Ok(())
}

/// Before any `worktree_core` call, which runs `git status` in every worktree of the clone: each one
/// registered there is a plain worktree of this job, and no program is running in any.
fn check_clone(clone: &Path, trees: &Path, job: i64, origin: &Origin) -> Result<(), Refused> {
    let unlisted = |e: std::io::Error| Refused(format!("cannot list the clone's worktrees: {e}"));
    plain_git_dir(clone)?;
    // `worktree-core` honours replacement refs, which can make unmerged work look merged.
    let replaced = ["for-each-ref", "--format=%(refname)", "refs/replace/"];
    if !run(clone, origin.protocol, &replaced, GIT_TIME)?.is_empty() {
        return refuse("the clone has replacement refs");
    }
    no_submodule(clone, origin)?;
    let mut folders = vec![shown(clone)];
    let admins = clone.join(".git").join("worktrees");
    if exists(&admins)? {
        real_folder(&admins)?;
        for entry in fs::read_dir(&admins).map_err(unlisted)? {
            let admin = entry.map_err(unlisted)?.path();
            real_folder(&admin)?;
            let name = admin.file_name().unwrap_or_default().to_string_lossy();
            if !is_of_job(&name, job) || !own_record(&admin, trees) {
                return refuse(format!(
                    "the clone has a worktree that is not one of this job's ({})",
                    admin.display()
                ));
            }
            let path = trees.join(name.as_ref());
            if exists(&path)? {
                check_worktree(clone, &path, origin)?;
                folders.push(shown(&path));
            }
        }
    }
    // Where programs cannot be listed (Windows), the runner has nobody to ask, so everything stays.
    match proc::active(&folders) {
        Ok(running) if proc::available() && running.is_empty() => Ok(()),
        Ok(running) if !running.is_empty() => {
            refuse("a program is still running in the job's worktrees")
        }
        _ => refuse("cannot check for programs running in the job's worktrees"),
    }
}

/// The names of the job's attempts that still have a folder or a branch.
fn attempts_of(
    clone: &Path,
    trees: &Path,
    job: i64,
    origin: &Origin,
) -> Result<BTreeSet<String>, Refused> {
    let branches = run(
        clone,
        origin.protocol,
        &["for-each-ref", "--format=%(refname)", "refs/heads/queue/"],
        GIT_TIME,
    )?;
    let mut names: BTreeSet<String> = branches
        .lines()
        .filter_map(|l| l.strip_prefix("refs/heads/queue/"))
        .map(str::to_string)
        .collect();
    let unlisted = |e: std::io::Error| Refused(format!("cannot list worktrees: {e}"));
    for e in fs::read_dir(trees).map_err(unlisted)? {
        names.insert(
            e.map_err(unlisted)?
                .file_name()
                .to_string_lossy()
                .into_owned(),
        );
    }
    names.retain(|n| is_of_job(n, job));
    Ok(names)
}

/// Is the only thing between this worktree and its removal that git cannot see its commits as merged? Only
/// then can its branch, as the thing a merged pull request proves, get it removed. Its branch, `None` when
/// detached.
fn waits_for_proof(clone: &Path, path: &Path) -> Result<Option<Option<String>>, Refused> {
    let snap = git::snapshot(&shown(clone)).map_err(Refused)?;
    Ok(snap
        .worktrees
        .into_iter()
        .find(|w| git::norm_path(Path::new(&w.path)) == shown(path))
        // Both statuses come after the checks for uncommitted and conflicted files.
        .filter(|w| matches!(w.status.as_str(), "NEEDS PUSH" | "NEEDS MERGE"))
        .filter(|w| !w.is_main && w.locked.is_none() && git::ignored_files(&w.path).is_empty())
        .map(|w| w.branch.filter(|_| !w.detached)))
}

/// A squash or rebase merge of several commits leaves the worktree "not pushed" or "not merged" to git, so
/// `remove_worktree` refuses it. Then GitHub is the proof: the worktree lets go of its branch without
/// changing a file, `worktree-core` deletes the branch only if a merged pull request has exactly its tip,
/// and only then does the worktree move to the default branch, where it can be removed as usual. If it cannot
/// move, the branch is put back.
fn settle_by_pr(
    clone: &Path,
    path: &Path,
    default_commit: &str,
    origin: &Origin,
    done: &mut Cleaned,
) -> Result<(), Refused> {
    let branch = done.branch.clone();
    match waits_for_proof(clone, path)? {
        Some(on) if on.is_none() || on.as_deref() == Some(branch.as_str()) => {}
        _ => return Ok(()),
    }
    let git = |args: &[&str]| run(path, origin.protocol, args, GIT_TIME);
    let tip = |rev: &str| git(&["rev-parse", "--verify", rev]);
    if tip("HEAD")? != tip(&format!("refs/heads/{branch}"))? {
        return Ok(());
    }
    git(&["checkout", "--quiet", "--detach"])?;
    let deleted = actions::delete_branch_merged_by_pr(&shown(clone), &branch);
    if !deleted.ok {
        done.kept = Some(deleted.message);
        git(&["checkout", "--quiet", &branch, "--"])?;
        return Ok(());
    }
    // Recorded before anything else can fail.
    done.branch_removed = true;
    done.undo.extend(deleted.undo.clone());
    let moved = git(&[
        "checkout",
        "--quiet",
        "--no-overwrite-ignore",
        "--detach",
        default_commit,
    ]);
    if let Err(why) = moved {
        git(&["checkout", "--quiet", "-b", &branch])?;
        done.branch_removed = false;
        done.undo.retain(|u| Some(u) != deleted.undo.as_ref());
        return Err(why);
    }
    Ok(())
}

/// After a merge: remove the job's worktrees and branches that `worktree-core` proves safe to remove, and say
/// why the others were left.
pub fn clean_up(
    enabled: &Enabled,
    data_dir: &Path,
    job: &Job,
    token: &Token,
) -> Result<Vec<Cleaned>, Refused> {
    let origin = Origin::github(&job.repository, token);
    clean_up_from(enabled, data_dir, job, &origin)
}

pub(crate) fn clean_up_from(
    enabled: &Enabled,
    data_dir: &Path,
    job: &Job,
    origin: &Origin,
) -> Result<Vec<Cleaned>, Refused> {
    if !enabled.allows(&job.repository) {
        return refuse("the repository is not on the runner's list");
    }
    let settled = matches!(
        job.state,
        State::Merged | State::Done | State::NeedsDecision
    );
    if !job.merged || !settled || job.id <= 0 {
        return refuse("cleanup runs only after the job's pull request was merged");
    }
    git_is_new_enough(data_dir, origin.protocol)?;
    let clones = place(data_dir, "runner-clones", &job.repository)?;
    let trees = place(data_dir, "runner-worktrees", &job.repository)?;
    let name = clone_name(job.id);
    if !exists(&clones.join(&name))? {
        return Ok(Vec::new());
    }
    let clone = open_clone(&clones, &name)?;
    let (_, default_commit) = update(&clone, origin)?;

    let mut out = Vec::new();
    for slug in attempts_of(&clone, &trees, job.id, origin)? {
        let mut done = Cleaned {
            branch: format!("{PREFIX}{slug}"),
            worktree_removed: false,
            branch_removed: false,
            kept: None,
            undo: Vec::new(),
        };
        // One attempt's failure never loses what was done, or how to undo it.
        let path = trees.join(&slug);
        let result = check_clone(&clone, &trees, job.id, origin)
            .and_then(|()| clean_attempt(&clone, &path, &default_commit, origin, &mut done));
        if let Err(why) = result {
            done.kept = Some(why.0);
        }
        out.push(done);
    }
    Ok(out)
}

/// The caller has checked the clone.
fn clean_attempt(
    clone: &Path,
    path: &Path,
    default_commit: &str,
    origin: &Origin,
    done: &mut Cleaned,
) -> Result<(), Refused> {
    let repo = shown(clone);
    let branch = done.branch.clone();
    let full = format!("refs/heads/{branch}");
    let present = exists(path)?;
    if present {
        check_worktree(clone, path, origin)?;
    }
    let listed = run(
        clone,
        origin.protocol,
        &["worktree", "list", "--porcelain"],
        GIT_TIME,
    )?;
    let target = shown(path);
    let registered = listed
        .lines()
        .filter_map(|l| l.strip_prefix("worktree "))
        .any(|w| git::norm_path(Path::new(w)) == target);
    if present || registered {
        // Never acknowledge an unavailable process check: only a person can.
        let mut removed = actions::remove_worktree(&repo, &target, false);
        if !removed.ok && present {
            // An interrupted cleanup can leave a detached worktree without its branch. Putting the
            // branch back where HEAD is loses nothing and lets the proof run again.
            let head = run(
                path,
                origin.protocol,
                &["rev-parse", "--symbolic-full-name", "HEAD"],
                GIT_TIME,
            )?;
            let detached = head.trim() == "HEAD" && !has_ref(clone, origin, &full)?;
            if detached && waits_for_proof(clone, path)?.is_some() {
                run(
                    path,
                    origin.protocol,
                    &["checkout", "--quiet", "-b", &branch],
                    GIT_TIME,
                )?;
            }
            if has_ref(clone, origin, &full)? {
                settle_by_pr(clone, path, default_commit, origin, done)?;
                if done.branch_removed {
                    removed = actions::remove_worktree(&repo, &target, false);
                }
            }
        }
        if !removed.ok {
            done.kept.get_or_insert(removed.message);
            return Ok(());
        }
        done.undo.extend(removed.undo);
    }
    done.worktree_removed = true;
    if !has_ref(clone, origin, &full)? {
        done.branch_removed = true;
        return Ok(());
    }
    let mut r = actions::delete_branch(&repo, &branch);
    if !r.ok {
        r = actions::delete_branch_merged_by_pr(&repo, &branch);
    }
    if r.ok {
        done.branch_removed = true;
        done.undo.extend(r.undo);
    } else {
        done.kept = Some(r.message);
    }
    Ok(())
}

#[cfg(test)]
#[path = "worktree_tests.rs"]
mod tests;
