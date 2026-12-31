//! What a project's work is made with: the MCP servers in `.mcp.json`, the tools declared in `.agentic/project.toml`,
//! the language toolchains its files point to, the asset folders they fill, and the branches and pull requests the work lands in. For the app's Toolchain tab only:
//! nothing here is part of [`Project`], so MCP, command-line and export answers never carry it.
//!
//! Read-only: files, `git` query commands and the `gh` reads of [`crate::activity`]. No tool is ever run.
//!
//! `.mcp.json` can hold secrets. It is read into a shape that has room for each server's name and command and nothing
//! else; the command is used for one look-up and dropped, and a parse error is never quoted.

use crate::activity::{self, PullState, RepoActivity};
use crate::agents::{classify, Agent, Kind, Role, Signals};
use crate::git::{self, find_bin};
use crate::manifest::{self, safe_rel_path};
use crate::model::Project;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

const MCP_FILE: &str = ".mcp.json";
const MAX_MCP_BYTES: u64 = 256 * 1024;
const MAX_SERVERS: usize = 30;
const MAX_TOOLS: usize = 30;
const MAX_NAME: usize = 60;
/// How many entries of the repository root are looked at for subfolders, and how many subfolders are then checked.
const MAX_ENTRIES: usize = 2000;
const MAX_SUBFOLDERS: usize = 200;
/// Subfolders that hold other people's code or build output.
const SKIPPED_FOLDERS: &[&str] = &["build", "dist", "node_modules", "target", "vendor"];
const MAX_PATTERNS: usize = 10;
const MAX_TARGETS: usize = 12;
const MAX_MERGED: usize = 4;
const MAX_COMMITS: &str = "100";
const MAX_HISTORY: &str = "200";
/// How far a commit's time may be from the pull request's merge time for it to be the one that merged it.
const MERGE_SLACK_SECS: i64 = 3600;
/// Where installers put programs outside a desktop app's search path, under the home folder.
const HOME_BINS: &[&str] = &[
    ".asdf/shims",
    ".bun/bin",
    ".cargo/bin",
    ".deno/bin",
    ".local/share/mise/shims",
    ".pyenv/shims",
    ".volta/bin",
    "go/bin",
];
/// Programs that version managers install where a desktop app does not look. Not finding one says nothing.
const RUNTIMES: &[&str] = &[
    "bun", "bunx", "deno", "java", "node", "npm", "npx", "pipx", "pnpm", "python", "python3",
    "ruby", "uv", "uvx", "yarn",
];

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ToolKind {
    Mcp,
    App,
    /// A language toolchain, told from a file in the project. Never written in `[[tools]]`.
    Language,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Availability {
    Found,
    Missing,
    /// It cannot be told from files and the program search path.
    Unknown,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Tool {
    pub name: String,
    pub kind: ToolKind,
    pub status: Availability,
    /// Listed in `.mcp.json`.
    pub detected: bool,
    /// Listed in `.agentic/project.toml`.
    pub declared: bool,
    /// The language, for [`ToolKind::Language`].
    pub language: Option<&'static str>,
    /// The file that revealed a language toolchain, from the repository root, with `/` between parts.
    pub file: Option<String>,
    pub makes: Option<String>,
    /// Index into [`Toolchain::folders`].
    pub folder: Option<usize>,
    pub branches: Vec<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    pub path: String,
    pub makes: Option<String>,
    /// Git-tracked files; `None` when git could not say.
    pub files: Option<u32>,
}

/// An agent, or a commit author with no sign of one. Authors are numbered: their names and addresses are not returned.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Who {
    pub agent: Option<Agent>,
    pub author: Option<u32>,
    /// Different commits of its among those read: branches built on each other share some.
    pub commits: u32,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Work {
    /// Index into [`Toolchain::who`].
    pub who: usize,
    /// Commits read. 0 when only the pull request's own details name it.
    pub commits: u32,
    /// Only reviewed or helped, as far as the records say.
    pub involved_only: bool,
    /// Asset folders its commits changed.
    pub folders: Vec<usize>,
    /// It also changed files outside them, or no files were read.
    pub other: bool,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    pub branch: String,
    pub pr: Option<u32>,
    pub title: Option<String>,
    pub url: Option<String>,
    /// `open` | `merged` | `branch`
    pub state: &'static str,
    pub work: Vec<Work>,
    /// Asset folders changed here.
    pub folders: Vec<usize>,
    /// Indexes of the tools whose branch patterns match.
    pub needs: Vec<usize>,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Toolchain {
    pub tools: Vec<Tool>,
    pub folders: Vec<Folder>,
    pub who: Vec<Who>,
    pub targets: Vec<Target>,
    /// Branches and pull requests left out to keep the picture readable.
    pub more: u32,
    /// Fixed sentences: they never quote a file.
    pub warnings: Vec<String>,
    /// As [`RepoActivity::github`].
    pub github: String,
}

/// The machine the availability check looks at.
struct Machine<'a> {
    on_path: &'a dyn Fn(&str) -> bool,
    /// Folders that hold app bundles; empty where there are no bundles.
    app_dirs: Vec<PathBuf>,
}

// ---------------------------------------------------------------------------------------------------------------
// .mcp.json

#[derive(Deserialize)]
struct McpFile {
    #[serde(default, rename = "mcpServers")]
    servers: BTreeMap<String, McpServer>,
}

/// Every other key (arguments, environment, headers, URL) is skipped while parsing and never held.
#[derive(Deserialize)]
struct McpServer {
    #[serde(default)]
    command: Option<String>,
}

fn label(s: &str) -> Option<String> {
    let s = s.trim();
    (!s.is_empty() && s.chars().count() <= MAX_NAME && !s.chars().any(char::is_control))
        .then(|| s.to_string())
}

/// Server names with their commands, from `.mcp.json` inside `root`.
fn mcp_servers(root: &Path, warnings: &mut Vec<String>) -> Vec<(String, Option<String>)> {
    let file = root.join(MCP_FILE);
    if fs::symlink_metadata(&file).is_err() {
        return vec![];
    }
    let mut refuse = |why: &str| {
        warnings.push(format!(".mcp.json was not read: {why}."));
        vec![]
    };
    let (Ok(full), Ok(base)) = (fs::canonicalize(&file), fs::canonicalize(root)) else {
        return refuse("its link could not be followed");
    };
    if !full.starts_with(&base) {
        return refuse("it links to a file outside the repository");
    }
    if !fs::metadata(&full).is_ok_and(|m| m.is_file()) {
        return refuse("it is not a regular file");
    }
    let mut text = String::new();
    let read =
        fs::File::open(&full).and_then(|f| f.take(MAX_MCP_BYTES + 1).read_to_string(&mut text));
    if read.is_err() {
        return refuse("it could not be read as UTF-8 text");
    }
    if text.len() as u64 > MAX_MCP_BYTES {
        return refuse("it is larger than 256 KiB");
    }
    // the parser's message can quote a value from the file, so it is dropped
    let Ok(parsed) = serde_json::from_str::<McpFile>(&text) else {
        return refuse("it is not in the expected form");
    };
    let total = parsed.servers.len();
    let out: Vec<_> = parsed
        .servers
        .into_iter()
        .filter_map(|(name, s)| Some((label(&name)?, s.command)))
        .take(MAX_SERVERS)
        .collect();
    if out.len() < total {
        warnings.push("Some servers in .mcp.json were left out.".into());
    }
    out
}

/// Can the server's program be found? Only looks; runs nothing.
fn command_status(root: &Path, command: Option<&str>, machine: &Machine) -> Availability {
    let Some(c) = command.map(str::trim).filter(|c| !c.is_empty()) else {
        return Availability::Unknown;
    };
    // a variable is filled in by the program that starts the server
    if c.contains('$') || c.starts_with('~') {
        return Availability::Unknown;
    }
    // looking at a network share would connect to whatever host the project names; Windows takes either slash
    if c.chars().take_while(|x| matches!(x, '/' | '\\')).count() > 1 {
        return Availability::Unknown;
    }
    let spaced = c.chars().any(char::is_whitespace);
    if c.contains('/') || c.contains('\\') {
        let path = Path::new(c);
        let full = if path.is_absolute() {
            path.to_path_buf()
        } else {
            root.join(path)
        };
        return match fs::metadata(full) {
            Ok(m) if m.is_file() => Availability::Found,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && path.is_absolute() && !spaced => {
                Availability::Missing
            }
            _ => Availability::Unknown,
        };
    }
    if (machine.on_path)(c) {
        Availability::Found
    } else if spaced || RUNTIMES.contains(&c) {
        Availability::Unknown
    } else {
        Availability::Missing
    }
}

/// Is an app with this name installed? A bundle that only contains the name (a versioned one, say) is not proof either way.
fn app_status(name: &str, machine: &Machine) -> Availability {
    let lower = name.to_lowercase();
    let want = lower.strip_suffix(".app").unwrap_or(&lower).to_string();
    if (machine.on_path)(&want) {
        return Availability::Found;
    }
    let mut near = false;
    let mut looked = false;
    let mut pending: Vec<(PathBuf, bool)> =
        machine.app_dirs.iter().map(|d| (d.clone(), true)).collect();
    while let Some((dir, top)) = pending.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        looked = true;
        for e in entries.flatten() {
            let file = e.file_name().to_string_lossy().to_lowercase();
            match file.strip_suffix(".app") {
                Some(stem) if stem == want => return Availability::Found,
                Some(stem) => near |= stem.contains(&want),
                // apps sit one folder down at most (suites, Utilities)
                None if top && e.path().is_dir() => pending.push((e.path(), false)),
                None => {}
            }
        }
    }
    if looked && !near {
        Availability::Missing
    } else {
        Availability::Unknown
    }
}

// ---------------------------------------------------------------------------------------------------------------
// .agentic/project.toml [[tools]]

#[derive(Debug, PartialEq)]
struct Declared {
    name: String,
    kind: ToolKind,
    makes: Option<String>,
    folder: Option<String>,
    branches: Vec<String>,
}

/// A folder inside the repository, without `./` and trailing slashes. The repository itself is not an asset folder.
fn folder_name(s: &str) -> Option<String> {
    if !safe_rel_path(s) || s.chars().any(char::is_control) {
        return None;
    }
    let parts: Vec<&str> = s
        .split('/')
        .filter(|p| !p.is_empty() && *p != ".")
        .collect();
    (!parts.is_empty()).then(|| parts.join("/"))
}

fn declared_entry(v: &toml::Value) -> Result<(Declared, bool), &'static str> {
    let t = v.as_table().ok_or("it is not a table")?;
    let text = |k: &str| t.get(k).map(|v| v.as_str());
    let name = text("name")
        .flatten()
        .and_then(label)
        // the name is used to look for an app, so it cannot be a path
        .filter(|n| !n.contains(['/', '\\']) && !n.starts_with('.'))
        .ok_or("name must be short text without slashes")?;
    let kind = match text("kind").flatten() {
        Some("mcp") => ToolKind::Mcp,
        Some("app") => ToolKind::App,
        _ => return Err("kind must be \"mcp\" or \"app\""),
    };
    let makes = match text("makes") {
        None => None,
        Some(v) => Some(v.and_then(label).ok_or("makes must be short text")?),
    };
    let folder = match text("folder") {
        None => None,
        Some(v) => Some(
            v.and_then(folder_name)
                .ok_or("folder must be a path inside the repository, without \"..\"")?,
        ),
    };
    let branches = match t.get("branches") {
        None => vec![],
        Some(v) => v
            .as_array()
            .filter(|a| a.len() <= MAX_PATTERNS)
            .and_then(|a| {
                a.iter()
                    .map(|p| p.as_str().and_then(label))
                    .collect::<Option<Vec<_>>>()
            })
            .ok_or("branches must be a short list of branch patterns")?,
    };
    let unknown_keys = t
        .keys()
        .any(|k| !["name", "kind", "makes", "folder", "branches"].contains(&k.as_str()));
    let d = Declared {
        name,
        kind,
        makes,
        folder,
        branches,
    };
    Ok((d, unknown_keys))
}

fn declared_tools(root: &Path, warnings: &mut Vec<String>) -> Vec<Declared> {
    let text = match manifest::read_text(root) {
        Ok(Some(t)) => t,
        Ok(None) => return vec![],
        Err(_) => {
            warnings.push(".agentic/project.toml could not be read.".into());
            return vec![];
        }
    };
    if !matches!(manifest::parse(&text), manifest::ManifestState::Valid(_)) {
        warnings.push(".agentic/project.toml was not used, so no tools were read from it.".into());
        return vec![];
    }
    let Some(value) = toml::from_str::<toml::Table>(&text)
        .ok()
        .and_then(|mut t| t.remove("tools"))
    else {
        return vec![];
    };
    let Some(list) = value.as_array() else {
        warnings.push("tools in .agentic/project.toml must be written as [[tools]].".into());
        return vec![];
    };
    if list.len() > MAX_TOOLS {
        warnings.push(format!("Only the first {MAX_TOOLS} tools were read."));
    }
    let mut out: Vec<Declared> = vec![];
    for (i, v) in list.iter().take(MAX_TOOLS).enumerate() {
        let n = i + 1;
        match declared_entry(v) {
            Ok((d, unknown_keys)) => {
                if out.iter().any(|x| x.name == d.name) {
                    warnings.push(format!("Tool {n} was ignored: its name is already listed."));
                    continue;
                }
                if unknown_keys {
                    warnings.push(format!("Tool {n} has a field this app does not know."));
                }
                out.push(d);
            }
            Err(why) => warnings.push(format!("Tool {n} was ignored: {why}.")),
        }
    }
    out
}

/// `*` stands for any run of characters, slashes included. Everything else is literal.
fn matches(pattern: &str, name: &str) -> bool {
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or("");
    let Some(mut rest) = name.strip_prefix(first) else {
        return false;
    };
    let mut tail: Vec<&str> = parts.collect();
    let Some(last) = tail.pop() else {
        return rest.is_empty();
    };
    for part in tail {
        match rest.find(part) {
            Some(at) => rest = &rest[at + part.len()..],
            None => return false,
        }
    }
    rest.ends_with(last)
}

// ---------------------------------------------------------------------------------------------------------------
// Language toolchains

/// A program the project's files point to: its name, its language and the first file that said so.
#[derive(Debug, PartialEq)]
struct Toolkit {
    program: &'static str,
    language: &'static str,
    file: String,
}

/// The names a language's program can be started by. python.org's Windows installer makes no `python3`.
fn program_names(program: &'static str, windows: bool) -> Vec<&'static str> {
    match program {
        "python3" if windows => vec!["python3", "py", "python"],
        _ => vec![program],
    }
}

/// Windows puts a `python.exe` and a `python3.exe` here that only open the Store when Python is not installed.
fn store_alias(name: &str, found: &Path) -> bool {
    matches!(name, "python" | "python3")
        && found
            .parent()
            .and_then(Path::file_name)
            .is_some_and(|d| d.eq_ignore_ascii_case("WindowsApps"))
}

/// A regular file; a symlink is not followed.
fn plain_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
}

/// The repository root ("") and its immediate subfolders, each as a prefix for a file name.
fn project_folders(root: &Path) -> Vec<String> {
    let mut subfolders: Vec<String> = fs::read_dir(root)
        .into_iter()
        .flatten()
        .take(MAX_ENTRIES)
        .flatten()
        // the entry's own type, so a link to a folder is not one
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        // the name as it is on disk: a trimmed one can be a different entry, such as a link
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| {
            label(n).is_some() && !n.starts_with('.') && !SKIPPED_FOLDERS.contains(&n.as_str())
        })
        .collect();
    // the order of a folder listing differs between computers
    subfolders.sort();
    subfolders.truncate(MAX_SUBFOLDERS);
    std::iter::once(String::new())
        .chain(subfolders.into_iter().map(|n| format!("{n}/")))
        .collect()
}

/// Told from which files exist; none is opened and nothing is run.
fn language_toolkits(root: &Path) -> Vec<Toolkit> {
    // (lockfile, the package manager it names)
    const NODE_LOCKS: &[(&str, &str)] = &[
        ("pnpm-lock.yaml", "pnpm"),
        ("yarn.lock", "yarn"),
        ("bun.lock", "bun"),
        ("bun.lockb", "bun"),
        ("package-lock.json", "npm"),
    ];
    let has = |prefix: &str, name: &str| plain_file(&root.join(format!("{prefix}{name}")));
    let mut out: Vec<Toolkit> = vec![];
    let mut add = |program, language, file: String| {
        if !out.iter().any(|t| t.program == program) {
            out.push(Toolkit {
                program,
                language,
                file,
            });
        }
    };
    for dir in project_folders(root) {
        let file = |name: &str| format!("{dir}{name}");
        if has(&dir, "Cargo.toml") {
            add("cargo", "Rust", file("Cargo.toml"));
        }
        if has(&dir, "package.json") {
            add("node", "JavaScript", file("package.json"));
            // a workspace member has no lockfile of its own: the one at the root covers it
            let own = NODE_LOCKS.iter().any(|(lock, _)| has(&dir, lock));
            let at = if own { dir.as_str() } else { "" };
            for (lock, manager) in NODE_LOCKS {
                if has(at, lock) {
                    add(manager, "JavaScript", format!("{at}{lock}"));
                }
            }
        }
        if let Some(found) = ["pyproject.toml", "requirements.txt"]
            .into_iter()
            .find(|n| has(&dir, n))
        {
            add("python3", "Python", file(found));
            // as above, for a uv workspace
            if let Some(at) = [dir.as_str(), ""].into_iter().find(|at| has(at, "uv.lock")) {
                add("uv", "Python", format!("{at}uv.lock"));
            }
        }
        if has(&dir, "go.mod") {
            add("go", "Go", file("go.mod"));
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------------------------
// Git history

struct Commit {
    sha: String,
    author: String,
    signals: Signals,
    files: Vec<String>,
}

fn query(root: &Path, args: &[&str]) -> Option<String> {
    let mut all = vec!["-c", "core.fsmonitor=false", "-c", "core.quotepath=false"];
    all.extend_from_slice(args);
    git::run(root, &all).ok()
}

/// The first of the local and `origin` refs of a branch that exists. Full ref names cannot be read as options.
fn branch_ref(root: &Path, branch: &str) -> Option<String> {
    [
        format!("refs/heads/{branch}"),
        format!("refs/remotes/origin/{branch}"),
    ]
    .into_iter()
    .find(|r| query(root, &["rev-parse", "--verify", "--quiet", r]).is_some())
}

fn commits(root: &Path, limit: &str, range: &str) -> Vec<Commit> {
    let Some(out) = query(
        root,
        &[
            "log",
            "-n",
            limit,
            "--no-show-signature",
            "--no-renames",
            "--name-only",
            "--format=%x00%H%x1f%ae%x1f%ce%x1f%B%x1f",
            range,
            "--",
        ],
    ) else {
        return vec![];
    };
    out.split('\0')
        .filter_map(|entry| {
            let mut f = entry.splitn(4, '\u{1f}');
            let (sha, author, committer, rest) = (f.next()?, f.next()?, f.next()?, f.next()?);
            // from the end: a message may hold the separator, and its lines are not file names
            let (message, files) = rest.rsplit_once('\u{1f}')?;
            let mut signals = activity::commit_signals(message);
            signals.author_email = Some(author.to_string());
            signals.committer_email = Some(committer.to_string());
            Some(Commit {
                sha: sha.to_string(),
                author: author.to_lowercase(),
                signals,
                files: files
                    .lines()
                    .filter(|l| !l.is_empty())
                    .map(str::to_string)
                    .collect(),
            })
        })
        .collect()
}

/// The commit on the default branch that brought a pull request in, going by the subject GitHub writes for a merge or a
/// squash. The subject alone is not proof (a fork carries its upstream's numbers, and a message can cite one), so the
/// commit must also be from the time of the merge.
fn landed(history: &str, number: u32, merged_at: i64) -> Option<&str> {
    let squash = format!("(#{number})");
    let merge = format!("Merge pull request #{number} ");
    history.lines().find_map(|l| {
        let mut f = l.splitn(3, ' ');
        let (sha, time, subject) = (f.next()?, f.next()?.parse::<i64>().ok()?, f.next()?);
        ((subject.ends_with(&squash) || subject.starts_with(&merge))
            && time.abs_diff(merged_at) <= MERGE_SLACK_SECS as u64)
            .then_some(sha)
    })
}

#[derive(Default)]
struct People {
    who: Vec<Who>,
    authors: Vec<String>,
    /// Commit ids per entry of `who`.
    seen: Vec<HashSet<String>>,
}

impl People {
    fn index(&mut self, w: Who) -> usize {
        let same = |x: &Who| x.agent == w.agent && x.author == w.author;
        match self.who.iter().position(same) {
            Some(i) => i,
            None => {
                self.seen.push(HashSet::new());
                self.who.push(w);
                self.who.len() - 1
            }
        }
    }
    fn agent(&mut self, a: Agent) -> usize {
        self.index(Who {
            agent: Some(a),
            author: None,
            commits: 0,
        })
    }
    fn author(&mut self, email: &str) -> usize {
        let n = match self.authors.iter().position(|a| a == email) {
            Some(i) => i,
            None => {
                self.authors.push(email.to_string());
                self.authors.len() - 1
            }
        };
        self.index(Who {
            agent: None,
            author: Some(n as u32 + 1),
            commits: 0,
        })
    }
}

fn in_folder(folders: &[Folder], file: &str) -> Option<usize> {
    folders.iter().position(|f| {
        file.strip_prefix(&f.path)
            .is_some_and(|r| r.starts_with('/'))
    })
}

/// Who did what among these commits and the pull request's own attribution.
fn work_on(
    people: &mut People,
    folders: &[Folder],
    list: &[Commit],
    named: &[(Agent, Role)],
) -> (Vec<Work>, Vec<usize>) {
    let mut by: BTreeMap<usize, (u32, bool, BTreeSet<usize>, bool)> = BTreeMap::new();
    let mut touched = BTreeSet::new();
    for c in list {
        let found = classify(Kind::Commit, &c.signals);
        let mut who: Vec<(usize, bool)> = found
            .agents
            .iter()
            .map(|a| (people.agent(a.agent), a.role == Role::Authored))
            .collect();
        // no agent claims to have made it, so its author did
        if !who.iter().any(|(_, authored)| *authored) {
            who.push((people.author(&c.author), true));
        }
        let inside: BTreeSet<usize> = c
            .files
            .iter()
            .filter_map(|f| in_folder(folders, f))
            .collect();
        let other = c.files.is_empty() || c.files.iter().any(|f| in_folder(folders, f).is_none());
        touched.extend(inside.iter().copied());
        for (i, authored) in who {
            people.seen[i].insert(c.sha.clone());
            let e = by.entry(i).or_default();
            e.0 += 1;
            e.1 |= authored;
            e.2.extend(inside.iter().copied());
            e.3 |= other;
        }
    }
    for (agent, role) in named {
        let e = by.entry(people.agent(*agent)).or_default();
        e.1 |= *role == Role::Authored;
        e.3 |= e.0 == 0;
    }
    let work = by
        .into_iter()
        .map(|(who, (commits, authored, folders, other))| Work {
            who,
            commits,
            involved_only: !authored,
            folders: folders.into_iter().collect(),
            other,
        })
        .collect();
    (work, touched.into_iter().collect())
}

struct Candidate {
    branch: String,
    pr: Option<u32>,
    title: Option<String>,
    url: Option<String>,
    state: &'static str,
    merged_at: Option<i64>,
    agents: Vec<(Agent, Role)>,
}

/// Open pull requests, then branches without one, then the latest merged pull requests.
fn candidates(p: &Project, a: &RepoActivity, tools: &[Tool]) -> (Vec<Candidate>, u32) {
    let named = |x: &activity::PullRecord| x.agents.iter().map(|a| (a.agent, a.role)).collect();
    let from = |x: &activity::PullRecord, state| Candidate {
        branch: x.branch.clone(),
        pr: Some(x.number),
        title: Some(x.title.clone()),
        url: Some(x.url.clone()),
        state,
        merged_at: x.merged_at,
        agents: named(x),
    };
    let mut open: Vec<Candidate> = a
        .pulls
        .iter()
        .filter(|x| x.state == PullState::Open)
        .map(|x| from(x, "open"))
        .collect();
    // what the scan listed, when GitHub could not be asked again
    for x in &p.prs {
        if !a.pulls.iter().any(|y| y.number == x.number) {
            open.push(Candidate {
                branch: x.branch.clone(),
                pr: Some(x.number),
                title: Some(x.title.clone()),
                url: Some(x.url.clone()),
                state: "open",
                merged_at: None,
                agents: vec![],
            });
        }
    }
    let mut merged: Vec<&activity::PullRecord> = a
        .pulls
        .iter()
        .filter(|x| x.state == PullState::Merged)
        .collect();
    merged.sort_by_key(|x| std::cmp::Reverse(x.merged_at));
    let has_pull =
        |b: &str| open.iter().any(|c| c.branch == b) || merged.iter().any(|x| x.branch == b);
    let needed = |b: &str| {
        tools
            .iter()
            .any(|t| t.branches.iter().any(|x| matches(x, b)))
    };
    let mut branches: Vec<&crate::model::Branch> = p
        .branches
        .iter()
        .filter(|b| !b.is_default && !has_pull(&b.name))
        .filter(|b| needed(&b.name) || b.status != "merged" && b.ahead > 0)
        .collect();
    branches.sort_by_key(|b| (!needed(&b.name), std::cmp::Reverse(b.last_commit_ts)));
    let mut all = open;
    all.extend(branches.into_iter().map(|b| Candidate {
        branch: b.name.clone(),
        pr: None,
        title: None,
        url: None,
        state: "branch",
        merged_at: None,
        agents: vec![],
    }));
    let total = all.len() + merged.len();
    let room = MAX_TARGETS - merged.len().min(MAX_MERGED);
    all.truncate(room);
    let left = MAX_TARGETS - all.len();
    all.extend(
        merged
            .into_iter()
            .take(left.min(MAX_MERGED))
            .map(|x| from(x, "merged")),
    );
    let more = (total - all.len()) as u32;
    (all, more)
}

fn tracked_files(root: &Path, folder: &str) -> Option<u32> {
    let spec = format!(":(literal){folder}/");
    let out = query(root, &["ls-files", "-z", "--", &spec])?;
    Some(out.split('\0').filter(|f| !f.is_empty()).count() as u32)
}

fn status_of(
    root: &Path,
    d: &Declared,
    servers: &[(String, Option<String>)],
    machine: &Machine,
) -> Availability {
    match d.kind {
        ToolKind::App => app_status(&d.name, machine),
        // one that is not in .mcp.json may be set up for the user, which is not read
        ToolKind::Mcp => servers
            .iter()
            .find(|(n, _)| *n == d.name)
            .map_or(Availability::Unknown, |(_, c)| {
                command_status(root, c.as_deref(), machine)
            }),
        // not a kind `[[tools]]` can name
        ToolKind::Language => Availability::Unknown,
    }
}

fn tools_and_folders(
    root: &Path,
    machine: &Machine,
    warnings: &mut Vec<String>,
) -> (Vec<Tool>, Vec<Folder>) {
    let servers = mcp_servers(root, warnings);
    let mut declared = declared_tools(root, warnings);
    let mut folders: Vec<Folder> = vec![];
    let mut tools: Vec<Tool> = vec![];
    for d in declared.drain(..) {
        let server = servers
            .iter()
            .find(|(n, _)| d.kind == ToolKind::Mcp && *n == d.name);
        let status = status_of(root, &d, &servers, machine);
        let folder = d.folder.map(|path| {
            folders
                .iter()
                .position(|f| f.path == path)
                .unwrap_or_else(|| {
                    folders.push(Folder {
                        files: tracked_files(root, &path),
                        path,
                        makes: d.makes.clone(),
                    });
                    folders.len() - 1
                })
        });
        tools.push(Tool {
            name: d.name,
            kind: d.kind,
            status,
            detected: server.is_some(),
            declared: true,
            language: None,
            file: None,
            makes: d.makes,
            folder,
            branches: d.branches,
        });
    }
    for (name, command) in &servers {
        if tools
            .iter()
            .any(|t| t.kind == ToolKind::Mcp && t.name == *name)
        {
            continue;
        }
        tools.push(Tool {
            name: name.clone(),
            kind: ToolKind::Mcp,
            status: command_status(root, command.as_deref(), machine),
            detected: true,
            declared: false,
            language: None,
            file: None,
            makes: None,
            folder: None,
            branches: vec![],
        });
    }
    for kit in language_toolkits(root) {
        // an entry the project wrote itself keeps its settings
        if tools
            .iter()
            .any(|t| t.name.eq_ignore_ascii_case(kit.program))
        {
            continue;
        }
        // installers and version managers put these in many places, so not finding one says nothing
        let found = program_names(kit.program, cfg!(windows))
            .into_iter()
            .any(|n| (machine.on_path)(n));
        let status = if found {
            Availability::Found
        } else {
            Availability::Unknown
        };
        tools.push(Tool {
            name: kit.program.into(),
            kind: ToolKind::Language,
            status,
            detected: false,
            declared: false,
            language: Some(kit.language),
            file: Some(kit.file),
            makes: None,
            folder: None,
            branches: vec![],
        });
    }
    (tools, folders)
}

fn build(p: &Project, a: &RepoActivity, machine: &Machine) -> Toolchain {
    let mut out = Toolchain {
        github: a.github.clone(),
        ..Toolchain::default()
    };
    if p.remote_only {
        return out;
    }
    let root = Path::new(&p.path);
    (out.tools, out.folders) = tools_and_folders(root, machine, &mut out.warnings);
    if !p.git {
        // git would count the files of a repository around this folder
        out.folders.iter_mut().for_each(|f| f.files = None);
        return out;
    }
    let (list, more) = candidates(p, a, &out.tools);
    out.more = more;
    let base = p.default_branch.as_deref().and_then(|d| {
        [
            format!("refs/remotes/origin/{d}"),
            format!("refs/heads/{d}"),
        ]
        .into_iter()
        .find(|r| query(root, &["rev-parse", "--verify", "--quiet", r]).is_some())
    });
    let history = base.as_deref().and_then(|b| {
        query(
            root,
            &[
                "log",
                "-n",
                MAX_HISTORY,
                "--no-show-signature",
                "--format=%H %ct %s",
                b,
                "--",
            ],
        )
    });
    let mut people = People::default();
    for c in list {
        let log = if c.state == "merged" {
            match (history.as_deref(), c.pr, c.merged_at) {
                (Some(h), Some(n), Some(at)) => landed(h, n, at).map_or(vec![], |sha| {
                    let second = format!("{sha}^2");
                    if query(root, &["rev-parse", "--verify", "--quiet", &second]).is_some() {
                        commits(root, MAX_COMMITS, &format!("{sha}^1..{sha}^2"))
                    } else {
                        commits(root, "1", sha)
                    }
                }),
                _ => vec![],
            }
        } else if p.default_branch.as_deref() == Some(c.branch.as_str()) {
            // a fork's pull request from its own default branch: the local one of that name is not it
            vec![]
        } else {
            match (base.as_deref(), branch_ref(root, &c.branch)) {
                (Some(base), Some(head)) => commits(root, MAX_COMMITS, &format!("{base}..{head}")),
                _ => vec![],
            }
        };
        let mut agents = c.agents;
        if agents.is_empty() {
            let signals = Signals {
                branch: Some(c.branch.clone()),
                ..Signals::default()
            };
            agents = classify(Kind::Branch, &signals)
                .agents
                .iter()
                .map(|a| (a.agent, a.role))
                .collect();
        }
        let (work, folders) = work_on(&mut people, &out.folders, &log, &agents);
        let needs = out
            .tools
            .iter()
            .enumerate()
            .filter(|(_, t)| t.branches.iter().any(|x| matches(x, &c.branch)))
            .map(|(i, _)| i)
            .collect();
        out.targets.push(Target {
            branch: c.branch,
            pr: c.pr,
            title: c.title,
            url: c.url,
            state: c.state,
            work,
            folders,
            needs,
        });
    }
    for (w, seen) in people.who.iter_mut().zip(&people.seen) {
        w.commits = seen.len() as u32;
    }
    out.who = people.who;
    out
}

fn app_dirs() -> Vec<PathBuf> {
    if !cfg!(target_os = "macos") {
        return vec![];
    }
    let mut dirs = vec![
        PathBuf::from("/Applications"),
        PathBuf::from("/System/Applications"),
    ];
    if let Some(home) = std::env::var_os("HOME") {
        dirs.push(Path::new(&home).join("Applications"));
    }
    dirs
}

fn home_bins() -> Vec<PathBuf> {
    let Some(home) = std::env::var_os("HOME") else {
        return vec![];
    };
    let home = Path::new(&home);
    let mut dirs: Vec<PathBuf> = HOME_BINS.iter().map(|d| home.join(d)).collect();
    if let Ok(versions) = fs::read_dir(home.join(".nvm/versions/node")) {
        dirs.extend(versions.flatten().map(|v| v.path().join("bin")));
    }
    dirs
}

/// The languages the project's files point to, each once.
pub(crate) fn languages(root: &Path) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for t in language_toolkits(root) {
        if !out.iter().any(|l| l == t.language) {
            out.push(t.language.into());
        }
    }
    out
}

/// What people call some programs, and their command or app.
const COMMANDS: &[(&str, &str)] = &[
    ("aws cli", "aws"),
    ("claude code", "claude"),
    ("docker desktop", "docker"),
    ("github cli", "gh"),
    ("google cloud cli", "gcloud"),
    ("homebrew", "brew"),
    ("node.js", "node"),
    ("obs studio", "obs"),
    ("postgresql", "psql"),
    ("python 3", "python3"),
    ("stripe cli", "stripe"),
    ("supabase cli", "supabase"),
    ("vercel cli", "vercel"),
    ("vs code", "visual studio code"),
];

/// A program name as the owner writes it. It is used to look for a file, so it cannot be a path.
pub(crate) fn program_name(s: &str) -> Option<String> {
    label(s).filter(|n| !n.contains(['/', '\\', ':']) && !n.starts_with(['.', '~']))
}

/// Words no program's name has: an answer such as "check the repo" reads as one name, which nothing can ever find.
const MAX_NAME_WORDS: usize = 5;

pub(crate) fn sentence(s: &str) -> bool {
    optional_name(s).0.split_whitespace().count() > MAX_NAME_WORDS
}

/// The name without a closing "optional" or "(optional)", and whether there was one.
pub(crate) fn optional_name(s: &str) -> (&str, bool) {
    let s = s.trim();
    for end in ["(optional)", " optional"] {
        // `get` is None inside a character
        let cut = s.len().checked_sub(end.len());
        let Some((head, tail)) = cut.and_then(|n| Some((s.get(..n)?, s.get(n..)?))) else {
            continue;
        };
        let head = head.trim_end_matches([' ', ',', '-', ':']);
        if tail.eq_ignore_ascii_case(end) && !head.is_empty() {
            return (head, true);
        }
    }
    (s, false)
}

/// A program that the owner named: an MCP server of the project, else a command or an app. A name that leads nowhere is never "missing": it
/// can be written another way, be a server from the owner's own settings, or sit where nothing is looked for.
fn named_status(
    root: &Path,
    name: &str,
    servers: &[(String, Option<String>)],
    machine: &Machine,
) -> Availability {
    if let Some((_, c)) = servers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)) {
        return command_status(root, c.as_deref(), machine);
    }
    let lower = name.to_lowercase();
    let usual = COMMANDS.iter().find(|(n, _)| *n == lower).map(|(_, c)| *c);
    let found = usual
        .into_iter()
        .chain([lower.as_str()])
        .any(|n| app_status(n, machine) == Availability::Found)
        // Windows ignores case, and the check for its placeholder programs knows the small letters
        || (!cfg!(windows) && (machine.on_path)(name));
    if found {
        Availability::Found
    } else {
        Availability::Unknown
    }
}

pub(crate) struct Program {
    pub name: String,
    pub status: Availability,
    /// The owner said that the project can do without it.
    pub optional: bool,
}

/// The tools the project lists itself and those in `named`, and whether the whole list could be read.
pub(crate) fn declared_status(root: &Path, named: &[String]) -> (Vec<Program>, bool) {
    let mut warnings = vec![];
    let listed = declared_tools(root, &mut warnings);
    let whole = warnings.is_empty();
    if listed.is_empty() && named.is_empty() {
        return (vec![], whole);
    }
    let servers = mcp_servers(root, &mut vec![]);
    let all = with_machine(|machine| {
        let mut all: Vec<Program> = listed
            .into_iter()
            .map(|d| {
                let status = status_of(root, &d, &servers, machine);
                Program {
                    name: d.name,
                    status,
                    optional: false,
                }
            })
            .collect();
        for n in named {
            let (name, optional) = optional_name(n);
            let known = all.iter_mut().find(|x| x.name.eq_ignore_ascii_case(name));
            if let Some(x) = known {
                // the owner's word counts more than the list in the project
                x.optional |= optional;
            } else {
                all.push(Program {
                    name: name.into(),
                    status: named_status(root, name, &servers, machine),
                    optional,
                });
            }
        }
        all
    });
    (all, whole)
}

/// The toolchain of a checked-out project, with `activity` read for it.
pub fn read(p: &Project, activity: &RepoActivity) -> Toolchain {
    with_machine(|machine| build(p, activity, machine))
}

fn with_machine<T>(f: impl FnOnce(&Machine) -> T) -> T {
    let extra = home_bins();
    let on_path = |name: &str| {
        find_bin(name).is_some_and(|f| !(cfg!(windows) && store_alias(name, &f)))
            || extra.iter().any(|d| d.join(name).is_file())
    };
    f(&Machine {
        on_path: &on_path,
        app_dirs: app_dirs(),
    })
}

#[cfg(test)]
#[path = "toolchain_tests.rs"]
mod tests;
