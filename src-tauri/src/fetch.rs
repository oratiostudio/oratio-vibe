//! Fetch the branches of one project's GitHub repository, only when the owner clicks (docs/specs/companion.md, CA13).
//!
//! It writes objects and `refs/remotes/origin/` (with their reflog) into the repository, and nothing else: no branch, tag, file,
//! index, `FETCH_HEAD` or configuration. Not reachable from a scan, a timer, the command line or the MCP server.
//!
//! The repository's own configuration can name programs, addresses and refs, so git never talks to the network with it:
//!   1. the address is made here from the owner and name in `origin`: always `https://github.com/...`, and only https is allowed;
//!   2. the download runs in an empty, temporary git folder in the app's data folder, which has a configuration of its own and
//!      shares only the object store. The machine's git configuration is not read either, and every `GIT_*` variable is dropped;
//!   3. the new positions are then written with one `git update-ref` in the repository, with hooks off. That is the only write
//!      that reads its configuration, and a repository whose configuration defines hooks is refused before anything runs.
//!
//! What git prints is never shown: errors are fixed sentences.

use crate::launch::{sh_quote, strip_verbatim};
use project_core::git::find_bin;
use project_core::settings::{self, Saved};
use project_core::visibility::github_repo;
use project_runner::adapter::process;
use serde::Serialize;
use std::collections::BTreeMap;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const NETWORK_TIME: Duration = Duration::from_secs(120);
const LOCAL_TIME: Duration = Duration::from_secs(30);
/// Long, because stopping git while it saves can leave its lock files behind.
const SAVE_TIME: Duration = Duration::from_secs(600);
/// What git gets to clean up after itself when its time is over.
const GRACE: Duration = Duration::from_secs(5);
const NULL_DEVICE: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };
const TRACKING: &str = "refs/remotes/origin/";
const NEW: &str = "refs/new/";
/// The words of what [`checked`] is asked for, for its refusals.
pub(crate) struct Action {
    verb: &'static str,
    done: &'static str,
}
const FETCH: Action = Action {
    verb: "fetch",
    done: "fetched",
};
pub(crate) const PULL: Action = Action {
    verb: "pull",
    done: "pulled",
};

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Fetched {
    /// Branches of `origin` that were known and moved.
    pub moved: usize,
    /// Branches of `origin` that were not known here.
    pub added: usize,
}

/// Where to fetch from. The app only ever makes one with [`github`]; the tests use a folder.
struct Source {
    url: String,
    protocol: &'static str,
}

fn github(origin: &str) -> Result<Source, String> {
    let repo = github_repo(origin).ok_or("Only a project whose origin is on github.com can be fetched here. Use git fetch in a terminal.")?;
    Ok(Source {
        url: format!("https://github.com/{repo}.git"),
        protocol: "https",
    })
}

/// The whole fetch, for a project that the scan of the saved folder finds.
pub fn run(data: &Path, project: &str) -> Result<Fetched, String> {
    let Saved::Read(saved) = settings::read(data) else {
        return Err(
            "The folder to scan is not saved, so nothing is fetched. Press Scan first.".into(),
        );
    };
    let dir = std::fs::canonicalize(project).map_err(|_| "The project's folder was not found.")?;
    crate::cleanup::in_scan(&saved.root, &dir)
        .map_err(|_| "This project is not one the current scan found, so it is not fetched.")?;
    // git fetches from the first address when there are several
    let origin = query(&dir, &["config", "--get-all", "remote.origin.url"])
        .map_err(|_| "This project has no origin to fetch from, or its folder belongs to another user of this computer, which the app does not fetch.")?;
    let source = github(origin.lines().next().unwrap_or_default())?;
    fetch(data, &dir, &source, NETWORK_TIME)
}

fn fetch(data: &Path, dir: &Path, from: &Source, limit: Duration) -> Result<Fetched, String> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE
        .try_lock()
        .map_err(|_| "Another fetch is still running. Try again when it is done.")?;
    let common = checked(dir, &FETCH)?;
    let before = refs(ask(
        &common,
        &[
            "for-each-ref",
            "--format=%(objectname) %(refname)",
            TRACKING,
        ],
    )?);
    let local = refs(ask(
        &common,
        &[
            "for-each-ref",
            "--format=%(objectname) %(refname)",
            "refs/heads/",
        ],
    )?);

    let temp = Temp::new(data)?;
    let objects = common.join("objects");
    let there = |args: &[&str], input: String, limit| {
        let mut c = git(&temp.0, from.protocol).map_err(Failed::Said)?;
        // git's https reads a sign-in from ~/.netrc by itself: here it finds none
        c.env("GIT_OBJECT_DIRECTORY", shown(&objects))
            .env("HOME", shown(&temp.0))
            .args(args);
        output(c, input, limit)
    };
    let failed = |_| "The fetch could not be prepared. Nothing was changed.".to_string();
    there(
        &[
            "init",
            "--quiet",
            "--bare",
            "--template=",
            "--initial-branch=main",
            ".",
        ],
        String::new(),
        LOCAL_TIME,
    )
    .map_err(failed)?;
    // what is here already, so that only the rest is downloaded
    let have: String = before
        .values()
        .chain(local.values())
        .enumerate()
        .map(|(n, sha)| format!("create refs/have/{n} {sha}\n"))
        .collect();
    there(&["update-ref", "--stdin"], have, LOCAL_TIME).map_err(failed)?;
    let spec = format!("+refs/heads/*:{NEW}*");
    let args = [
        "fetch",
        "--quiet",
        "--no-tags",
        "--no-prune",
        "--no-recurse-submodules",
        "--no-auto-maintenance",
        "--no-write-fetch-head",
        "--no-write-commit-graph",
        "--",
        &from.url,
        &spec,
    ];
    there(&args, String::new(), limit).map_err(|e| e.words())?;
    let list = ["for-each-ref", "--format=%(objectname) %(refname)", NEW];
    let new = refs(there(&list, String::new(), LOCAL_TIME).map_err(|e| e.words())?);

    let (orders, fetched) = orders(&before, &new);
    if !orders.is_empty() {
        let mut c = within(&common)?;
        // --no-deref: a tracking ref that points at a branch is replaced, and the branch stays
        c.args([
            "update-ref",
            "--no-deref",
            "-m",
            "fetch: Oratio Vibe",
            "--stdin",
        ]);
        output(c, orders, SAVE_TIME).map_err(|e| match e {
            Failed::TimedOut => "Saving the new positions took too long and was stopped. Run git fetch in a terminal: it says what is in the way.",
            Failed::Said(_) =>
            "The new positions could not be saved, so none was. Something else may be using the repository, or a branch that was deleted on GitHub is in the way, or two names there differ only in upper and lower case: run git fetch --prune in a terminal."
        })?;
    }
    Ok(fetched)
}

/// What to tell `git update-ref`: each position is written only while the one read before still stands.
/// Nothing is ever deleted, also not what is gone on `origin`.
fn orders(before: &BTreeMap<String, String>, new: &BTreeMap<String, String>) -> (String, Fetched) {
    let (mut text, mut fetched) = (String::new(), Fetched::default());
    for (name, sha) in new {
        // refs/remotes/origin/HEAD says which branch is the default one, and is no branch
        let branch = name
            .strip_prefix(NEW)
            .filter(|b| *b != "HEAD" && readable(b));
        let Some(branch) = branch else {
            continue;
        };
        let to = format!("{TRACKING}{branch}");
        match before.get(&to) {
            Some(old) if old == sha => {}
            Some(old) => {
                text.push_str(&format!("update {to} {sha} {old}\n"));
                fetched.moved += 1;
            }
            None => {
                text.push_str(&format!("create {to} {sha}\n"));
                fetched.added += 1;
            }
        }
    }
    (text, fetched)
}

/// False for a name that was not UTF-8: it was changed when it was read, and written back it would name another ref.
fn readable(name: &str) -> bool {
    !name.contains(char::REPLACEMENT_CHARACTER)
}

/// Lines of `<object> <ref>`, by ref.
fn refs(text: String) -> BTreeMap<String, String> {
    text.lines()
        .filter_map(|l| l.split_once(' '))
        .map(|(sha, name)| (name.to_string(), sha.to_string()))
        .collect()
}

/// git in a checkout with the same hardening and no network, for `update.rs`. What git says is not passed on: the error
/// is only whether its time was over.
pub(crate) fn in_checkout(dir: &Path, args: &[String]) -> Result<String, bool> {
    let mut c = git(dir, "none").map_err(|_| false)?;
    c.args(args);
    output(c, String::new(), SAVE_TIME).map_err(|e| matches!(e, Failed::TimedOut))
}

/// The repository's git folder, when a fetch from outside can be written there safely.
pub(crate) fn checked(dir: &Path, action: &Action) -> Result<PathBuf, String> {
    let Action { verb, done } = action;
    let unread = |_| format!("The repository could not be read by git, so nothing is {done}.");
    let extension = || {
        format!("This repository uses a git extension that the app does not know, so it is not {done}. Use git {verb} in a terminal.")
    };
    let common = query(
        dir,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    );
    let common = PathBuf::from(common.map_err(unread)?.trim_end_matches(['\r', '\n']));
    // git would go on from here to another folder, and write there. A real common folder never has one.
    if there(&common.join("commondir")) {
        return Err(
            "The repository's git folder points at another one, so the app does not write there."
                .into(),
        );
    }
    let facts = ask(
        &common,
        &[
            "rev-parse",
            "--is-shallow-repository",
            "--show-object-format",
        ],
    )
    .map_err(unread)?;
    if facts.split_whitespace().collect::<Vec<_>>() != ["false", "sha1"] {
        return Err(format!("This is a shallow clone or uses another object format, which the app does not {verb}. Use git {verb} in a terminal."));
    }
    let mut c = within(&common)?;
    c.args(["config", "--name-only", "--list"]);
    let keys = output(c, String::new(), LOCAL_TIME).map_err(|e| unread(e.words()))?;
    for key in keys.lines().map(str::to_ascii_lowercase) {
        // switching off core.hooksPath does not switch these off
        if key.starts_with("hook.") {
            return Err(format!("This repository's git configuration defines hooks, which could run programs, so the app does not {verb} it. Use git {verb} in a terminal."));
        }
        if key == "extensions.partialclone"
            || (key.starts_with("remote.") && key.ends_with(".promisor"))
        {
            return Err(format!("This is a partial clone, which the app does not {verb}. Use git {verb} in a terminal."));
        }
        // the download would make files that the others who share it cannot change
        if key == "core.sharedrepository" {
            let set = ask(&common, &["config", "--get", &key]).map_err(unread)?;
            if !["false", "umask", "0"].contains(&set.trim()) {
                return Err(format!("Several users share this repository (core.sharedRepository), so the app does not {verb} it. Use git {verb} in a terminal."));
            }
        }
        // this one can also be the address of another repository, whose refs would be written then
        if key == "extensions.refstorage" {
            let set = ask(&common, &["config", "--get-all", &key]).map_err(unread)?;
            if set.lines().any(|v| !["files", "reftable"].contains(&v)) {
                return Err(extension());
            }
        }
        // an extension can change where git reads and writes, so only known ones pass
        if key.strip_prefix("extensions.").is_some_and(|e| {
            ![
                "noop",
                "noop-v1",
                "objectformat",
                "preciousobjects",
                "refstorage",
                "worktreeconfig",
            ]
            .contains(&e)
        }) {
            return Err(extension());
        }
    }
    // git also writes the log of HEAD when that is on the ref it moves
    let head = ask(
        &common,
        &["symbolic-ref", "--quiet", "--no-recurse", "HEAD"],
    );
    if head.is_ok_and(|h| !h.starts_with("refs/heads/")) {
        return Err(format!("What is checked out here is not a branch of your own, so the app does not {verb} it. Use git {verb} in a terminal."));
    }
    let is_link = |p: &str| common.join(p).is_symlink();
    let linked = ["objects", "refs", "logs", "reftable", "packed-refs"]
        .into_iter()
        .any(is_link)
        // new objects go into the folders right below
        || holds_link(&common.join("objects"), false)
        || ["refs", "logs", "reftable"]
            .iter()
            .any(|p| holds_link(&common.join(p), true));
    if linked {
        return Err("A folder inside the repository's git folder is a link or cannot be read, so the app does not write there.".into());
    }
    // git takes the names in this list as they are, and deletes tables that it has merged
    let tables = common.join("reftable/tables.list");
    if there(&tables) && !std::fs::read_to_string(&tables).is_ok_and(|t| !t.contains(['/', '\\'])) {
        return Err(
            "The repository's list of refs names files elsewhere, so the app does not write there."
                .into(),
        );
    }
    Ok(common)
}

/// Whether anything is at this path, a link to nowhere included. Yes when that cannot be told.
fn there(p: &Path) -> bool {
    !matches!(std::fs::symlink_metadata(p), Err(e) if e.kind() == ErrorKind::NotFound)
}

/// Whether there is a link in the folder. Yes when it cannot be listed: git can still follow what is in it.
fn holds_link(dir: &Path, deep: bool) -> bool {
    let all = match std::fs::read_dir(dir) {
        Ok(all) => all,
        Err(e) => return e.kind() != ErrorKind::NotFound,
    };
    all.into_iter().any(|e| {
        let Ok((path, kind)) = e.and_then(|e| Ok((e.path(), e.file_type()?))) else {
            return true;
        };
        kind.is_symlink() || (deep && kind.is_dir() && holds_link(&path, true))
    })
}

/// The temporary git folder, gone when the fetch is over. One at a time, so what a crash left is removed by the next.
struct Temp(PathBuf);

impl Temp {
    fn new(data: &Path) -> Result<Temp, String> {
        let at = data.join("fetching");
        let _ = std::fs::remove_dir_all(&at);
        std::fs::create_dir_all(data)
            .and_then(|()| std::fs::create_dir(&at))
            .map_err(|_| "The app's data folder could not be written, so nothing is fetched.")?;
        Ok(Temp(at))
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn shown(p: &Path) -> String {
    strip_verbatim(&p.to_string_lossy())
}

/// git in `dir` without the machine's configuration, hooks, prompts or background work. `protocol` is all it may connect with.
fn git(dir: &Path, protocol: &str) -> Result<Command, String> {
    let bin = find_bin("git")
        .filter(|p| p.is_absolute())
        .ok_or("git was not found.")?;
    let mut c = Command::new(bin);
    for (k, _) in std::env::vars_os() {
        let name = k.to_string_lossy().to_ascii_uppercase();
        if name.starts_with("GIT_") || name == "SSH_ASKPASS" {
            c.env_remove(k);
        }
    }
    c.arg("-C").arg(shown(dir));
    let hooks = format!("core.hooksPath={NULL_DEVICE}");
    let mut set = |s: &str| {
        c.args(["-c", s]);
    };
    for s in [
        hooks.as_str(),
        "core.fsmonitor=false",
        "core.commitGraph=false",
        "gc.auto=0",
        "maintenance.auto=false",
        "submodule.recurse=false",
        "credential.interactive=false",
        // an empty one drops every helper named before it
        "credential.helper=",
    ] {
        set(s);
    }
    // gh's own sign-in, for github.com only. It is not asked for a public repository.
    if let Some(gh) = find_bin("gh").filter(|p| p.is_absolute()) {
        let gh = sh_quote(&gh.to_string_lossy());
        // gh finds its sign-in from the real home, which the download is not given
        let home = std::env::var_os("HOME").map_or(String::new(), |h| {
            format!("HOME={} ", sh_quote(&h.to_string_lossy()))
        });
        set(&format!(
            "credential.https://github.com.helper=!{home}{gh} auth git-credential"
        ));
    }
    c.env("GIT_CONFIG_GLOBAL", NULL_DEVICE)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_ATTR_NOSYSTEM", "1")
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ASKPASS", "")
        // for the reflog: no text of the repository's configuration is written
        .env("GIT_COMMITTER_NAME", "Oratio Vibe")
        .env("GIT_COMMITTER_EMAIL", "oratio-vibe@localhost")
        .env("GIT_ALLOW_PROTOCOL", protocol)
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env("LC_ALL", "C");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW
        c.creation_flags(0x0800_0000);
    }
    Ok(c)
}

/// A read-only question to the repository.
fn query(dir: &Path, args: &[&str]) -> Result<String, String> {
    let mut c = git(dir, "none")?;
    c.args(args);
    output(c, String::new(), LOCAL_TIME).map_err(|e| e.words())
}

/// git on exactly this git folder, not on one that it looks for: what was checked is what is written.
fn within(common: &Path) -> Result<Command, String> {
    let mut c = git(common, "none")?;
    c.env("GIT_DIR", shown(common));
    Ok(c)
}

/// [`query`], [`within`] a git folder.
fn ask(common: &Path, args: &[&str]) -> Result<String, String> {
    let mut c = within(common)?;
    c.args(args);
    output(c, String::new(), LOCAL_TIME).map_err(|e| e.words())
}

enum Failed {
    TimedOut,
    /// What git printed. It can hold an address or a name, so it is only looked at, never shown.
    Said(String),
}

impl Failed {
    fn words(&self) -> String {
        let Failed::Said(text) = self else {
            return "The fetch took too long and was stopped. No branch position was changed."
                .into();
        };
        let has = |all: &[&str]| all.iter().any(|w| text.contains(w));
        if has(&["unable to get password",
            "could not read Username", "Authentication failed", "not found", "error: 401", "error: 403"]) {
            "GitHub did not let the app read this repository. Check with gh auth status that gh is signed in with an account that may."
        } else if has(&["Could not resolve", "Failed to connect", "Couldn't connect", "Connection", "timed out"]) {
            "GitHub could not be reached. Nothing was changed."
        } else if text.contains("case-insensitive") {
            "Two branches on GitHub differ only in upper and lower case, which this disk cannot hold. Nothing was changed."
        } else {
            "git could not fetch. Run git fetch in a terminal to see why."
        }
        .into()
    }
}

/// Run it with `input` and a time limit that also ends the programs it started.
fn output(mut c: Command, input: String, limit: Duration) -> Result<String, Failed> {
    let said = |e: std::io::Error| Failed::Said(e.kind().to_string());
    c.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    process::prepare(&mut c);
    let mut child = c.spawn().map_err(said)?;
    let mut tree = match process::Tree::of(&child) {
        Ok(tree) => tree,
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(said(e));
        }
    };
    let mut to = child.stdin.take().expect("piped");
    std::thread::spawn(move || {
        let _ = to.write_all(input.as_bytes());
    });
    fn drain(mut r: impl Read + Send + 'static) -> Receiver<String> {
        let (to, from) = channel();
        std::thread::spawn(move || {
            let mut b = Vec::new();
            let _ = r.read_to_end(&mut b);
            let _ = to.send(String::from_utf8_lossy(&b).into_owned());
        });
        from
    }
    let out = drain(child.stdout.take().expect("piped"));
    let err = drain(child.stderr.take().expect("piped"));
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if start.elapsed() < limit => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                tree.terminate();
                let end = Instant::now() + GRACE;
                while matches!(child.try_wait(), Ok(None)) && Instant::now() < end {
                    std::thread::sleep(Duration::from_millis(10));
                }
                tree.kill();
                let _ = child.kill();
                let _ = child.wait();
                return Err(Failed::TimedOut);
            }
        }
    };
    // a program that git left behind can hold these open
    let rest = || {
        limit
            .saturating_sub(start.elapsed())
            .max(Duration::from_secs(1))
    };
    let both = out
        .recv_timeout(rest())
        .and_then(|out| Ok((out, err.recv_timeout(rest())?)));
    let Ok((out, err)) = both else {
        tree.reaped();
        tree.kill();
        return Err(Failed::TimedOut);
    };
    if status.success() {
        Ok(out)
    } else {
        Err(Failed::Said(err))
    }
}

#[cfg(test)]
#[path = "fetch_tests.rs"]
mod tests;
