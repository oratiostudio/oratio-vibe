use crate::git::{self, find_bin};
use crate::model::*;
use crate::parse;
use regex::Regex;
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug)]
pub struct ScanOptions {
    /// Ask `gh` (read-only) for open pull requests.
    pub use_gh: bool,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self { use_gh: true }
    }
}

const MAX_ITEMS: usize = 3000;
const MAX_CODE_TODOS: usize = 80;
const MAX_BRANCHES: usize = 60;
const MAX_TRACKER_FILES: usize = 60;
const MAX_TRACKED: usize = 1000;
const SKIP_DIRS: &[&str] = &[
    "node_modules",
    "target",
    "dist",
    "build",
    "vendor",
    "archive",
    "archived",
    "venv",
    "__pycache__",
    "Pods",
];

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Where the GitHub part of a scan comes from.
pub enum Github<'a> {
    /// GitHub lookups are off.
    Off,
    /// Ask now.
    Ask,
    /// Not asked yet: the project says so instead of "none".
    Unread,
    /// What an earlier [`read_github`] found. Used only while `origin` is still the repository it was read from.
    Kept(&'a GithubFacts),
}

pub fn scan_project(path: &str, opts: &ScanOptions) -> Result<Project, String> {
    scan_with(
        path,
        if opts.use_gh {
            Github::Ask
        } else {
            Github::Off
        },
    )
}

pub fn scan_with(path: &str, github: Github) -> Result<Project, String> {
    let root = PathBuf::from(path);
    if !root.is_dir() {
        return Err(format!("{path} is not a directory"));
    }
    let name = root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string());
    let is_git = root.join(".git").exists();
    let github_dir = root.join(".github").is_dir();

    let mut signals = agent_file_signals(&root);
    let mut p = Project {
        path: path.to_string(),
        name,
        git: is_git,
        github_dir,
        agentic: false,
        signals: vec![],
        branch: None,
        head: None,
        default_branch: None,
        folder: None,
        dirty: 0,
        remote: None,
        last_commit_ts: 0,
        worktrees: 0,
        worktree_detail: vec![],
        items: vec![],
        counts: Counts::default(),
        percent: 0,
        code_todos: vec![],
        code_todo_total: 0,
        sources: vec![],
        branches: vec![],
        prs: vec![],
        runner_branches: vec![],
        gh: "off".into(),
        queue: Default::default(),
        lead_prompt: None,
        ledgers: vec![],
        ledger_stamp: String::new(),
        manifest: Default::default(),
        tracked: vec![],
        log: vec![],
        goals: Default::default(),
        planned: Default::default(),
        cuts: Default::default(),
        changed: Default::default(),
        readiness: vec![],
        unanswered: 0,
        no_tracker: false,
        remote_only: false,
        remote_visibility: Default::default(),
        github_visibility: Default::default(),
        share_private_items: false,
    };

    if is_git {
        read_git(&root, &mut p, &mut signals);
        read_runner_branches(&root, &mut p, crate::exposure::data_dir().as_deref());
    }

    let roadmap_found = read_trackers(&root, &mut p);
    if let Some(default) = p.default_branch.as_deref() {
        // a file that the manifest lists counts also when it has no rows here yet
        let listed = declared_trackers(&p.manifest);
        let mut files: Vec<String> = listed.iter().map(|t| norm_path(&t.path)).collect();
        files.extend(p.sources.iter().cloned());
        p.folder = crate::folder::read(&root, default, p.branch.as_deref(), &files);
    }

    if is_git {
        read_code_todos(&root, &mut p);
    }
    if is_git {
        match github {
            Github::Off => {}
            Github::Ask => read_github(&root).apply(&mut p),
            Github::Kept(facts) if facts.origin == origin_config(&root) => {
                facts.clone().apply(&mut p)
            }
            _ if p.remote.is_none() => p.gh = "no-remote".into(),
            _ => p.gh = UNREAD.into(),
        }
    }

    // PR links: an unfinished item that cites an open PR is in flight
    let open: Vec<u32> = p.prs.iter().map(|x| x.number).collect();
    for it in p.items.iter_mut() {
        if it.state == State::Todo && it.refs.iter().any(|r| open.contains(r)) {
            it.state = State::Partial;
        }
    }
    for (n, it) in p.items.iter_mut().enumerate() {
        it.id = format!("i{n}");
    }
    p.goals = crate::goals::tie(std::mem::take(&mut p.goals.list), &p.items);
    p.planned = crate::planning::read(&root, &p.items);
    for (n, it) in p.code_todos.iter_mut().enumerate() {
        it.id = format!("c{n}");
    }
    for it in &p.items {
        match it.state {
            State::Done => p.counts.done += 1,
            State::Partial => p.counts.partial += 1,
            State::Todo => p.counts.todo += 1,
            State::Blocked => p.counts.blocked += 1,
        }
    }
    p.percent = p.counts.percent();
    p.no_tracker = !roadmap_found && !p.items.iter().any(|i| i.kind == Kind::Issue);
    p.queue = crate::queue::build_queue(&p);
    if is_git {
        p.changed = crate::ages::read(&root, &p);
    }
    p.lead_prompt = crate::queue::find_lead_prompt(&root);
    p.ledgers = crate::ledger::find_ledgers(&root, crate::ledger::DEFAULT_PATTERNS);
    p.ledger_stamp = crate::changes::files_stamp(&root, &p.ledgers);
    signals.sort();
    signals.dedup();
    p.agentic = !signals.is_empty();
    p.signals = signals;
    let survey = match crate::exposure::data_dir() {
        Some(data) => crate::survey::read(&data, &p).ok(),
        None => Some(Default::default()),
    };
    p.readiness = crate::readiness::read(&p, None, survey.as_ref());
    p.unanswered = crate::survey::open_count(&p, survey.as_ref());
    Ok(p)
}

/// Read every tracker into `p`, and say whether a roadmap was found.
fn read_trackers(root: &Path, p: &mut Project) -> bool {
    // trackers: files found by name, plus the ones the manifest lists. A path in the manifest wins over the name rule.
    p.manifest = crate::manifest::read(root);
    let declared = declared_trackers(&p.manifest);
    let files = named_trackers(root, &declared);
    let mut roadmap_found = false;
    for rel in files {
        let full = root.join(&rel);
        let Ok(meta) = fs::metadata(&full) else {
            continue;
        };
        if meta.len() > 600_000 {
            continue;
        }
        let Ok(text) = fs::read_to_string(&full) else {
            continue;
        };
        let Some(role) = parse::role_for(&rel) else {
            continue;
        };
        let found = parse::parse_markdown(&rel, &text, &role);
        if !found.is_empty() {
            roadmap_found = true;
            p.cuts
                .extend(crate::marks::cut_line(&text).map(|n| (rel.clone(), n as u32)));
            p.sources.push(rel);
            p.items.extend(found);
        }
        if p.items.len() >= MAX_ITEMS {
            p.items.truncate(MAX_ITEMS);
            break;
        }
    }
    let mut seen_declared: Vec<String> = Vec::new();
    for t in &declared {
        let rel = norm_path(&t.path);
        if seen_declared.contains(&rel) {
            continue;
        }
        seen_declared.push(rel.clone());
        if t.kind == crate::manifest::TrackerKind::Goals {
            continue; // read below: goals are not rows
        }
        let Some(full) = crate::manifest::resolve_inside(root, &rel) else {
            continue;
        };
        let Ok(meta) = fs::metadata(&full) else {
            continue;
        };
        if meta.len() > 600_000 {
            continue;
        }
        let Ok(text) = fs::read_to_string(&full) else {
            continue;
        };
        let role = parse::role_for_kind(&rel, t.kind);
        let found = parse::parse_markdown(&rel, &text, &role);
        let logged = add_log(p, &rel, &text, t.kind);
        if found.is_empty() && !logged {
            continue;
        }
        if t.kind == crate::manifest::TrackerKind::Roadmap {
            p.cuts
                .extend(crate::marks::cut_line(&text).map(|n| (rel.clone(), n as u32)));
        }
        p.sources.push(rel);
        if t.kind == crate::manifest::TrackerKind::Roadmap {
            roadmap_found = true;
            p.items.extend(found);
            p.items.truncate(MAX_ITEMS);
        } else {
            for item in found {
                if p.tracked.len() < MAX_TRACKED {
                    p.tracked.push(TrackedItem { kind: t.kind, item });
                }
            }
        }
    }
    p.goals.list = crate::goals::read(root);
    for g in &p.goals.list {
        if !p.sources.contains(&g.file) {
            p.sources.push(g.file.clone());
        }
    }
    // logs the manifest does not list are read by name, for the log alone
    for (rel, kind) in crate::decisions::NAMED {
        if seen_declared.iter().any(|d| d.eq_ignore_ascii_case(rel)) {
            continue;
        }
        let text = crate::manifest::resolve_inside(root, rel)
            .filter(|f| fs::metadata(f).is_ok_and(|m| m.is_file() && m.len() <= 600_000))
            .and_then(|f| fs::read_to_string(f).ok());
        if text.is_some_and(|t| add_log(p, rel, &t, kind)) {
            p.sources.push(rel.to_string());
        }
    }
    for (n, t) in p.tracked.iter_mut().enumerate() {
        t.item.id = format!("t{n}");
    }
    roadmap_found
}

/// Add the decisions or risks of one file to the project's log. False when it holds none.
pub(crate) fn add_log(
    p: &mut Project,
    rel: &str,
    text: &str,
    kind: crate::manifest::TrackerKind,
) -> bool {
    let Some(kind) = crate::decisions::kind_of(kind) else {
        return false;
    };
    let found = crate::decisions::parse(rel, text, kind);
    let any = !found.is_empty();
    p.log.extend(found);
    p.log.truncate(crate::decisions::MAX_ENTRIES);
    any
}

fn norm_path(s: &str) -> String {
    s.trim_start_matches("./").to_string()
}

fn declared_trackers(
    manifest: &crate::manifest::ManifestState,
) -> Vec<crate::manifest::ManifestTracker> {
    match manifest {
        crate::manifest::ManifestState::Valid(m) => m.trackers.clone(),
        _ => vec![],
    }
}

/// One file that rows are read from, and how.
pub(crate) struct Tracker {
    pub file: String,
    /// Set where its rows are the project's work items.
    pub items: Option<parse::FileRole>,
    pub log: Option<crate::decisions::LogKind>,
}

/// Every file that work items or the log are read from, by the same rules as [`read_trackers`].
pub(crate) fn trackers(root: &Path) -> Vec<Tracker> {
    use crate::manifest::TrackerKind as K;
    let declared = declared_trackers(&crate::manifest::read(root));
    let mut out: Vec<Tracker> = vec![];
    for t in &declared {
        let file = norm_path(&t.path);
        if out.iter().all(|o| o.file != file) {
            out.push(Tracker {
                items: (t.kind == K::Roadmap).then(|| parse::role_for_kind(&file, t.kind)),
                log: crate::decisions::kind_of(t.kind),
                file,
            });
        }
    }
    for file in named_trackers(root, &declared) {
        let items = parse::role_for(&file);
        out.push(Tracker {
            file,
            items,
            log: None,
        });
    }
    for (rel, kind) in crate::decisions::NAMED {
        if !out.iter().any(|o| o.file.eq_ignore_ascii_case(rel)) && root.join(rel).is_file() {
            out.push(Tracker {
                file: rel.into(),
                items: None,
                log: crate::decisions::kind_of(kind),
            });
        }
    }
    out
}

/// Trackers found by their file name, without the ones the manifest lists.
fn named_trackers(root: &Path, declared: &[crate::manifest::ManifestTracker]) -> Vec<String> {
    let declared: Vec<String> = declared.iter().map(|t| norm_path(&t.path)).collect();
    let mut files = Vec::new();
    collect_trackers(root, root, 0, &mut files);
    files.retain(|f| !declared.contains(f));
    files.sort();
    files.truncate(MAX_TRACKER_FILES);
    files
}

/// The files a scan reads tasks, runs and prompts from, relative to `root`, whether or not they exist now.
pub(crate) fn watched_files(root: &Path) -> Vec<String> {
    let declared = declared_trackers(&crate::manifest::read(root));
    let mut files = named_trackers(root, &declared);
    files.extend(declared.iter().map(|t| norm_path(&t.path)));
    files.extend(crate::decisions::NAMED.map(|(f, _)| f.to_string()));
    files.extend(crate::goals::NAMED.map(String::from));
    files.push(crate::manifest::MANIFEST_PATH.to_string());
    files.extend(crate::ledger::find_ledgers(
        root,
        crate::ledger::DEFAULT_PATTERNS,
    ));
    files.extend(crate::queue::find_lead_prompt(root));
    files.extend(crate::readiness::watched_files(root));
    files
}

/// The task rows of a project as its files say now: no git, no GitHub.
pub fn task_rows(root: &Path) -> Vec<Item> {
    let mut p = Project::default();
    read_trackers(root, &mut p);
    p.items
}

pub(crate) fn agent_file_signals(root: &Path) -> Vec<String> {
    let checks: &[(&str, &str)] = &[
        ("CLAUDE.md", "CLAUDE.md"),
        ("CLAUDE.local.md", "CLAUDE.local.md"),
        (".claude", ".claude/"),
        ("AGENTS.md", "AGENTS.md"),
        ("GEMINI.md", "GEMINI.md"),
        (".cursor", ".cursor/"),
        (".cursorrules", ".cursorrules"),
        (".windsurfrules", ".windsurfrules"),
        (".github/copilot-instructions.md", "Copilot instructions"),
        (".github/agents", ".github/agents/"),
        (".mcp.json", ".mcp.json"),
        (".aider.conf.yml", "aider config"),
    ];
    checks
        .iter()
        .filter(|(f, _)| root.join(f).exists())
        .map(|(_, l)| l.to_string())
        .collect()
}

fn read_git(root: &Path, p: &mut Project, signals: &mut Vec<String>) {
    p.branch = git::run(root, &["rev-parse", "--abbrev-ref", "HEAD"])
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && s != "HEAD");
    p.remote = git::run(root, &["remote", "get-url", "origin"])
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let last = git::run(root, &["log", "-1", "--format=%ct %H"]).ok();
    let mut last = last.iter().flat_map(|s| s.split_whitespace());
    p.last_commit_ts = last.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    p.head = last.next().map(str::to_string);
    p.dirty = git::run(root, &["status", "--porcelain=v1", "-uno"])
        .map(|s| s.lines().count() as u32)
        .unwrap_or(0);

    let default = git::run(
        root,
        &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"],
    )
    .ok()
    .map(|s| s.trim().trim_start_matches("origin/").to_string())
    .filter(|s| !s.is_empty())
    .or_else(|| {
        ["main", "master", "trunk", "develop"]
            .iter()
            .find(|b| {
                git::run(
                    root,
                    &[
                        "rev-parse",
                        "--verify",
                        "--quiet",
                        &format!("refs/heads/{b}"),
                    ],
                )
                .is_ok()
            })
            .map(|b| b.to_string())
    })
    .or_else(|| p.branch.clone());
    p.default_branch = default.clone();

    // worktrees: path per branch
    let mut wt_of: std::collections::HashMap<String, String> = Default::default();
    if let Ok(out) = git::run(root, &["worktree", "list", "--porcelain"]) {
        let (mut cur_path, mut count) = (String::new(), 0u32);
        for l in out.lines() {
            if let Some(x) = l.strip_prefix("worktree ") {
                cur_path = x.to_string();
                count += 1;
            } else if let Some(b) = l.strip_prefix("branch refs/heads/") {
                wt_of.insert(b.to_string(), cur_path.clone());
            }
        }
        p.worktrees = count;
    }

    // branches (most recent first)
    let fmt = "%(refname:short)%09%(committerdate:unix)%09%(HEAD)%09%(subject)";
    if let Ok(out) = git::run(
        root,
        &[
            "for-each-ref",
            "--sort=-committerdate",
            &format!("--format={fmt}"),
            "refs/heads",
        ],
    ) {
        for l in out.lines().take(MAX_BRANCHES) {
            let c: Vec<&str> = l.splitn(4, '\t').collect();
            if c.len() < 4 {
                continue;
            }
            let bname = c[0].to_string();
            let ts: i64 = c[1].parse().unwrap_or(0);
            let is_default = Some(&bname) == default.as_ref();
            let (mut ahead, mut behind) = (0u32, 0u32);
            if let (Some(d), false) = (&default, is_default) {
                if let Ok(o) = git::run(
                    root,
                    &[
                        "rev-list",
                        "--left-right",
                        "--count",
                        &format!("{d}...{bname}"),
                    ],
                ) {
                    let mut it = o.split_whitespace();
                    behind = it.next().and_then(|x| x.parse().ok()).unwrap_or(0);
                    ahead = it.next().and_then(|x| x.parse().ok()).unwrap_or(0);
                }
            }
            let age_days = (now() - ts).max(0) / 86_400;
            let status = if is_default {
                "default"
            } else if ahead == 0 {
                "merged"
            } else if age_days <= 14 {
                "active"
            } else if age_days <= 60 {
                "idle"
            } else {
                "stale"
            };
            p.branches.push(Branch {
                worktree: wt_of.get(&bname).cloned(),
                name: bname,
                is_default,
                current: c[2] == "*",
                ahead,
                behind,
                last_commit_ts: ts,
                last_subject: c[3].to_string(),
                status: status.into(),
                pr: None,
            });
        }
    }

    // agent co-authorship in recent history
    if let Ok(out) = git::run(root, &["log", "-n", "100", "--format=%x00%B"]) {
        let agent = Regex::new(AGENT_TRAILER).unwrap();
        let n = out.split('\0').filter(|c| agent.is_match(c)).count();
        if n > 0 {
            signals.push(format!("{n} of last 100 commits co-authored by an agent"));
        }
    }
    if p.branches.iter().any(|b| {
        ["claude/", "codex/", "copilot/", "cursor/", "agent/"]
            .iter()
            .any(|pre| b.name.starts_with(pre))
    }) {
        signals.push("agent-named branches".into());
    }
}

/// A co-author trailer of a coding agent, looked for in recent commits. Antigravity counts only as the whole name, which is
/// also a word; Grok Build is found by Cursor's address or by its own whole name.
const AGENT_TRAILER: &str = r"(?im)co-authored-by:(?:[^\n]*(?:claude|copilot|cursor|codex|gemini|aider|devin|anthropic)|[ \t]*(?:grok build|(?:google )?antigravity)[ \t\r]*(?:<|$))";

const MAX_RUNNER_BRANCHES: usize = 200;

/// The lead runner builds in its own clone, so its branches are not among this checkout's. Read the ones it pushed, and the
/// names of its job worktrees (`runner-worktrees/<owner>/<name>/<branch words>` in the app's data folder) for those it has
/// not. Only names are read, and nothing runs in the runner's folders.
fn read_runner_branches(root: &Path, p: &mut Project, data_dir: Option<&Path>) {
    let unmerged = p
        .default_branch
        .as_ref()
        .map(|d| format!("refs/remotes/origin/{d}"))
        .filter(|r| git::run(root, &["rev-parse", "--verify", "--quiet", r]).is_ok())
        .map(|r| format!("--no-merged={r}"));
    let mut args = vec!["for-each-ref", "--format=%(refname:strip=3)"];
    args.extend(unmerged.as_deref());
    args.push("refs/remotes/origin/queue");
    // Only the pushed refs are capped: a job worktree's claim is never dropped.
    let mut found: Vec<String> = git::run(root, &args)
        .map(|o| {
            o.lines()
                .take(MAX_RUNNER_BRANCHES)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();

    found.extend(runner_job_branches(p.remote.as_deref(), data_dir));
    found.sort();
    found.dedup();
    p.runner_branches = found;
}

/// The branches the runner has job worktrees for, by the names of their folders.
pub(crate) fn runner_job_branches(remote: Option<&str>, data_dir: Option<&Path>) -> Vec<String> {
    // The runner keys its folders by the lower-cased repository name.
    let repository = remote
        .and_then(crate::links::remote_slug)
        .map(|s| s.to_ascii_lowercase());
    let (Some(data), Some((owner, name))) = (
        data_dir,
        repository.as_deref().and_then(|r| r.split_once('/')),
    ) else {
        return vec![];
    };
    if [owner, name].iter().any(|part| matches!(*part, "." | "..")) {
        return vec![];
    }
    let trees = data.join("runner-worktrees").join(owner).join(name);
    fs::read_dir(trees)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| format!("queue/{}", e.file_name().to_string_lossy()))
        .collect()
}

fn read_code_todos(root: &Path, p: &mut Project) {
    let args = [
        "grep",
        "-n",
        "-I",
        "-E",
        r"(^|[^A-Za-z])(TODO|FIXME|HACK)[:( ]",
        "--",
        ".",
        ":!*.md",
        ":!*.lock",
        ":!*lock.json",
        ":!*.min.js",
        ":!*.svg",
        ":!*.snap",
        ":!node_modules",
        ":!vendor",
        ":!dist",
    ];
    let Ok(out) = git::run(root, &args) else {
        return;
    };
    let tag = Regex::new(r"\b(TODO|FIXME|HACK)\b").unwrap();
    for l in out.lines() {
        let mut parts = l.splitn(3, ':');
        let (Some(f), Some(n), Some(body)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        p.code_todo_total += 1;
        if p.code_todos.len() >= MAX_CODE_TODOS {
            continue;
        }
        let t = tag.find(body).map(|m| m.as_str().to_string());
        let text = body
            .split_once(t.as_deref().unwrap_or("TODO"))
            .map(|x| x.1)
            .unwrap_or(body)
            .trim_start_matches([':', '(', ')', ' '])
            .to_string();
        let (text, full_text) = match parse::clean_with_full(&text) {
            (t, _) if t.is_empty() => parse::clean_with_full(body),
            found => found,
        };
        p.code_todos.push(Item {
            id: String::new(),
            hash: crate::queue::item_hash(&text),
            text,
            state: State::Todo,
            kind: Kind::CodeTodo,
            file: f.to_string(),
            line: n.parse().unwrap_or(0),
            section: String::new(),
            refs: vec![],
            tag: t,
            row_id: None,
            full_text,
            depends: None,
            bare: None,
            source: Default::default(),
            done_when: None,
        });
    }
}

/// `Project::gh` while GitHub lookups are on and the first answer has not come.
pub const UNREAD: &str = "unread";

/// What GitHub said about one project. It holds titles, so it stays in memory.
#[derive(Serialize, Clone, Debug, Default)]
pub struct GithubFacts {
    /// Every address `origin` had when this was read (see [`origin_config`]).
    pub origin: String,
    /// `owner/name` when `origin` is on GitHub.
    pub repo: Option<String>,
    pub visibility: crate::manifest::Visibility,
    /// As `Project::gh`.
    pub gh: String,
    pub prs: Vec<Pr>,
    /// `None` when they could not be read.
    pub issues: Option<Vec<Item>>,
}

impl GithubFacts {
    /// Why pull requests or issues could not be read, if they could not.
    pub fn problem(&self) -> Option<&str> {
        if self.gh == "no-gh" {
            Some("the gh command was not found")
        } else if let Some(why) = self.gh.strip_prefix("error: ") {
            Some(why)
        } else if self.gh == "ok" && self.issues.is_none() {
            Some("the issues could not be read")
        } else {
            None
        }
    }

    /// This answer, with what could not be read now taken from `before`. The visibility is always the new one: a "public"
    /// that could not be confirmed again does not hold.
    pub fn or_before(mut self, before: Option<&GithubFacts>) -> Self {
        let Some(before) = before.filter(|b| b.origin == self.origin) else {
            return self;
        };
        if self.gh == "no-gh" || self.gh.starts_with("error") {
            self.prs = before.prs.clone();
        }
        if self.issues.is_none() && self.gh != "no-remote" {
            self.issues = before.issues.clone();
        }
        self
    }

    pub fn same(&self, other: &GithubFacts) -> bool {
        serde_json::to_string(self).ok() == serde_json::to_string(other).ok()
    }

    fn apply(self, p: &mut Project) {
        p.github_visibility = self.visibility;
        p.gh = self.gh;
        p.prs = self.prs;
        for b in p.branches.iter_mut() {
            b.pr = p.prs.iter().find(|x| x.branch == b.name).map(|x| x.number);
        }
        p.items.extend(self.issues.unwrap_or_default());
    }
}

/// The settings that decide which repositories `origin` is: its fetch and push addresses, and rewrites of them.
pub fn origin_config(root: &Path) -> String {
    origin_config_within(root, 20).unwrap_or_default()
}

pub(crate) fn origin_config_within(root: &Path, secs: u64) -> Result<String, String> {
    let args = [
        "config",
        "--get-regexp",
        r"^(remote\.origin\.(url|pushurl)|url\..*)$",
    ];
    let out = git::run_limited(root, &args, secs, 100_000)?;
    // git ends with an error and says nothing when no setting matches
    if out.success || out.stderr.trim().is_empty() {
        Ok(out.stdout)
    } else {
        Err(out.stderr.trim().to_string())
    }
}

fn origin_url(root: &Path) -> Option<String> {
    git::run(root, &["remote", "get-url", "origin"])
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// `owner/name` when the host of `origin` is exactly github.com: another server's names are not sent there.
pub(crate) fn origin_repo(root: &Path) -> Option<String> {
    crate::visibility::github_repo(&origin_url(root)?)
}

/// Ask GitHub, through `gh`, for the visibility, the open pull requests and the issues of a project.
pub fn read_github(root: &Path) -> GithubFacts {
    read_github_while(root, &|| true)
}

/// The same, asking nothing more once `go` says no. What was not asked reads as an error, never as "none".
pub(crate) fn read_github_while(root: &Path, go: &dyn Fn() -> bool) -> GithubFacts {
    let origin = origin_config(root);
    let remote = origin_url(root);
    let visibility = match &remote {
        Some(_) => crate::visibility::origin_visibility_while(root, go),
        None => Default::default(),
    };
    let (gh, prs) = if go() {
        read_prs(root, remote.as_deref())
    } else {
        ("error: stopped".into(), vec![])
    };
    let issues = go()
        .then(|| read_issues(root, remote.as_deref(), &prs))
        .flatten();
    GithubFacts {
        origin,
        repo: remote.as_deref().and_then(crate::visibility::github_repo),
        visibility,
        gh,
        prs,
        issues,
    }
}

/// The most open pull requests read for one project.
pub(crate) const MAX_PRS: usize = 40;
/// The most issues read for one project, open and closed.
pub(crate) const MAX_ISSUES: usize = 100;

fn read_prs(root: &Path, remote: Option<&str>) -> (String, Vec<Pr>) {
    if !remote.is_some_and(|r| r.contains("github.com")) {
        return ("no-remote".into(), vec![]);
    }
    let Some(gh) = find_bin("gh") else {
        return ("no-gh".into(), vec![]);
    };
    let args = [
        "pr",
        "list",
        "--state",
        "open",
        "--limit",
        &MAX_PRS.to_string(),
        "--json",
        "number,title,headRefName,isCrossRepository,isDraft,url,updatedAt,author",
    ];
    let out = match git::run_timeout(&gh, root, &args, 12) {
        Ok(out) => out,
        Err(e) => return (format!("error: {e}"), vec![]),
    };
    let v: serde_json::Value = serde_json::from_str(&out).unwrap_or_default();
    let Some(list) = v.as_array() else {
        return ("error: gh gave no list".into(), vec![]);
    };
    let prs = list
        .iter()
        .map(|x| Pr {
            number: x["number"].as_u64().unwrap_or(0) as u32,
            title: x["title"].as_str().unwrap_or("").to_string(),
            branch: x["headRefName"].as_str().unwrap_or("").to_string(),
            fork: x["isCrossRepository"].as_bool().unwrap_or(false),
            is_draft: x["isDraft"].as_bool().unwrap_or(false),
            url: x["url"].as_str().unwrap_or("").to_string(),
            updated_at: x["updatedAt"].as_str().unwrap_or("").to_string(),
            author: x["author"]["login"].as_str().unwrap_or("").to_string(),
        })
        .collect();
    ("ok".into(), prs)
}

/// The most merged pull requests read for the chat.
pub(crate) const MAX_MERGED: usize = 30;

/// A pull request that has been merged, as the chat is told of it.
pub(crate) struct Merged {
    pub number: u32,
    pub title: String,
    /// The day, as GitHub gives it (UTC).
    pub day: String,
}

/// The newest merged pull requests of a project, newest first. `None` when GitHub could not be asked.
pub(crate) fn read_merged(root: &Path, remote: Option<&str>) -> Option<Vec<Merged>> {
    if !remote.is_some_and(|r| r.contains("github.com")) {
        return None;
    }
    let gh = find_bin("gh")?;
    let limit = MAX_MERGED.to_string();
    let args = [
        "pr",
        "list",
        "--state",
        "merged",
        "--limit",
        &limit,
        "--json",
        "number,title,mergedAt",
    ];
    merged_of(&git::run_timeout(&gh, root, &args, 12).ok()?)
}

fn merged_of(out: &str) -> Option<Vec<Merged>> {
    let v: serde_json::Value = serde_json::from_str(out).ok()?;
    let mut list: Vec<(String, Merged)> = v
        .as_array()?
        .iter()
        .map(|x| {
            let at = x["mergedAt"].as_str().unwrap_or("").to_string();
            let merged = Merged {
                number: x["number"].as_u64().unwrap_or(0) as u32,
                title: x["title"].as_str().unwrap_or("").to_string(),
                day: at.chars().take(10).collect(),
            };
            (at, merged)
        })
        .collect();
    // gh lists by when they were opened
    list.sort_by(|a, b| b.0.cmp(&a.0));
    Some(list.into_iter().map(|(_, m)| m).collect())
}

/// GitHub issues as read-only items: open ones as to do (blocked or in progress by label, or in flight when an open pull request
/// cites them), closed-as-completed ones as done. Closed as not planned are left out. `None` when they could not be read.
fn read_issues(root: &Path, remote: Option<&str>, prs: &[Pr]) -> Option<Vec<Item>> {
    if !remote.is_some_and(|r| r.contains("github.com")) {
        return None;
    }
    let gh = find_bin("gh")?;
    let args = [
        "issue",
        "list",
        "--state",
        "all",
        "--limit",
        &MAX_ISSUES.to_string(),
        "--json",
        "number,title,state,stateReason,labels",
    ];
    let out = match git::run_timeout(&gh, root, &args, 12) {
        Ok(out) => out,
        // an answer, not a failure: this repository has none
        Err(e) if e.contains("disabled issues") => return Some(vec![]),
        Err(_) => return None,
    };
    let v: serde_json::Value = serde_json::from_str(&out).ok()?;
    v.as_array()?;
    let cited: Vec<u32> = prs.iter().flat_map(|x| parse::pr_refs(&x.title)).collect();
    Some(issue_items(&v, &cited))
}

fn issue_items(v: &serde_json::Value, cited: &[u32]) -> Vec<Item> {
    const MAX_ISSUES: usize = 100;
    let mut out = Vec::new();
    for x in v
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .take(MAX_ISSUES)
    {
        let n = x["number"].as_u64().unwrap_or(0) as u32;
        let title = x["title"].as_str().unwrap_or("");
        if n == 0 || title.trim().is_empty() {
            continue;
        }
        let labels: Vec<String> = x["labels"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|l| l["name"].as_str().map(parse::norm))
            .collect();
        let has_label = |words: &[&str]| labels.iter().any(|l| parse::any(l, words));
        let state = if x["state"].as_str() == Some("CLOSED") {
            if x["stateReason"].as_str() == Some("NOT_PLANNED") {
                continue;
            }
            State::Done
        } else if has_label(&["blocked", "on hold", "waiting", "parked"]) {
            State::Blocked
        } else if has_label(&["in progress", "wip", "doing", "in review"]) || cited.contains(&n) {
            State::Partial
        } else {
            State::Todo
        };
        let (text, full_text) = parse::clean_with_full(title);
        let hash = crate::queue::item_hash(&text);
        out.push(Item {
            id: String::new(),
            text,
            state,
            kind: Kind::Issue,
            file: format!("GitHub issue #{n}"),
            line: 0,
            section: "GitHub issues".into(),
            refs: vec![],
            tag: None,
            hash,
            row_id: None,
            full_text,
            depends: None,
            bare: None,
            source: Default::default(),
            done_when: None,
        });
    }
    out
}

/// Whether [`collect_trackers`] would take this file, by its path alone: for a file that is in a commit and not in the folder.
pub(crate) fn is_named_tracker(rel: &str) -> bool {
    let mut dirs: Vec<&str> = rel.split('/').collect();
    let name = dirs.pop().unwrap_or_default();
    let read = |d: &&str| !d.starts_with('.') && !SKIP_DIRS.contains(d);
    name.ends_with(".md")
        && dirs.len() <= 3
        && dirs.iter().all(read)
        && parse::role_for(rel).is_some()
}

pub(crate) fn collect_trackers(root: &Path, dir: &Path, depth: usize, out: &mut Vec<String>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let path = e.path();
        let Ok(ft) = e.file_type() else { continue };
        let name = e.file_name().to_string_lossy().into_owned();
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            if depth < 3 && !name.starts_with('.') && !SKIP_DIRS.contains(&name.as_str()) {
                collect_trackers(root, &path, depth + 1, out);
            }
        } else if name.ends_with(".md") {
            if let Ok(rel) = path.strip_prefix(root) {
                let rel = rel.to_string_lossy().replace('\\', "/");
                if parse::role_for(&rel).is_some() {
                    out.push(rel);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn merged_pull_requests_are_read_newest_merge_first() {
        let list = merged_of(
            r#"[{"number":2,"title":"b","mergedAt":"2026-01-01T09:00:00Z"},{"number":1,"title":"a","mergedAt":"2026-01-03T09:00:00Z"}]"#,
        )
        .unwrap();
        assert_eq!((list[0].number, list[0].day.as_str()), (1, "2026-01-03"));
        assert_eq!(list[1].number, 2);
        assert!(merged_of("not json").is_none());
    }

    fn git(dir: &Path, args: &[&str]) {
        let ok = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .status()
            .unwrap()
            .success();
        assert!(ok, "git {args:?}");
    }

    #[test]
    fn agent_trailers_are_told_from_names_that_hold_the_same_word() {
        let agent = Regex::new(AGENT_TRAILER).unwrap();
        for yes in [
            "x\n\nCo-Authored-By: Claude <a@b.c>",
            "Co-authored-by: Grok Build <cursoragent@cursor.com>",
            "Co-authored-by: Grok Build\r\nmore",
            "Co-authored-by: Google Antigravity <a@b.c>",
            "Co-authored-by: Antigravity",
        ] {
            assert!(agent.is_match(yes), "{yes}");
        }
        for no in [
            "Co-authored-by: Antigravity Jones <a@b.c>",
            "Co-authored-by: Ann Grok <a@b.c>",
            "Co-authored-by: Grok Builder <a@b.c>",
            "Co-authored-by:\nAntigravity",
        ] {
            assert!(!agent.is_match(no), "{no}");
        }
    }

    #[test]
    fn the_runners_branches_claim_without_being_local() {
        let t = tempfile::tempdir().unwrap();
        let (repo, data) = (t.path().join("repo"), t.path().join("data"));
        fs::create_dir_all(&repo).unwrap();
        let sh = |args: &[&str]| {
            let ok = std::process::Command::new("git")
                .arg("-C")
                .arg(&repo)
                .args([
                    "-c",
                    "user.name=t",
                    "-c",
                    "user.email=t@e.com",
                    "-c",
                    "commit.gpgsign=false",
                ])
                .args(args)
                .status()
                .unwrap()
                .success();
            assert!(ok, "git {args:?}");
        };
        sh(&["init", "-q", "-b", "main"]);
        sh(&["commit", "-q", "--allow-empty", "-m", "first"]);
        sh(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
        sh(&[
            "update-ref",
            "refs/remotes/origin/queue/merged-long-ago-j1a1",
            "HEAD",
        ]);
        sh(&["commit", "-q", "--allow-empty", "-m", "work"]);
        sh(&[
            "update-ref",
            "refs/remotes/origin/queue/add-export-screen-j2a1",
            "HEAD",
        ]);
        fs::create_dir_all(data.join("runner-worktrees/owner/name/fix-login-form-j3a1")).unwrap();
        fs::write(data.join("runner-worktrees/owner/name/not-a-folder"), "").unwrap();

        let mut p = Project {
            default_branch: Some("main".into()),
            remote: Some("git@github.com:Owner/Name.git".into()),
            ..Default::default()
        };
        read_runner_branches(&repo, &mut p, Some(&data));
        assert_eq!(
            p.runner_branches,
            ["queue/add-export-screen-j2a1", "queue/fix-login-form-j3a1"]
        );
        // without the app data folder, or for another repository, only the pushed ones
        p.remote = Some("https://github.com/owner/other".into());
        read_runner_branches(&repo, &mut p, Some(&data));
        assert_eq!(p.runner_branches, ["queue/add-export-screen-j2a1"]);
    }

    #[test]
    fn pushed_branches_never_crowd_out_a_job_worktree() {
        let t = tempfile::tempdir().unwrap();
        let (repo, data) = (t.path().join("repo"), t.path().join("data"));
        fs::create_dir_all(&repo).unwrap();
        let sh = |args: &[&str]| {
            let ok = std::process::Command::new("git")
                .arg("-C")
                .arg(&repo)
                .args([
                    "-c",
                    "user.name=t",
                    "-c",
                    "user.email=t@e.com",
                    "-c",
                    "commit.gpgsign=false",
                ])
                .args(args)
                .status()
                .unwrap()
                .success();
            assert!(ok, "git {args:?}");
        };
        sh(&["init", "-q", "-b", "main"]);
        sh(&["commit", "-q", "--allow-empty", "-m", "first"]);
        for i in 0..=MAX_RUNNER_BRANCHES {
            sh(&[
                "update-ref",
                &format!("refs/remotes/origin/queue/a{i:04}"),
                "HEAD",
            ]);
        }
        fs::create_dir_all(data.join("runner-worktrees/owner/name/zz-last-job-j3a1")).unwrap();

        let mut p = Project {
            remote: Some("git@github.com:owner/name.git".into()),
            ..Default::default()
        };
        read_runner_branches(&repo, &mut p, Some(&data));
        assert!(p
            .runner_branches
            .iter()
            .any(|b| b == "queue/zz-last-job-j3a1"));
        assert_eq!(p.runner_branches.len(), MAX_RUNNER_BRANCHES + 1);
    }

    #[test]
    fn scans_a_small_agentic_repo() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path();
        git(r, &["init", "-q", "-b", "main"]);
        git(r, &["config", "user.email", "t@t"]);
        git(r, &["config", "user.name", "t"]);
        fs::write(r.join("CLAUDE.md"), "rules").unwrap();
        fs::write(
            r.join("ROADMAP.md"),
            "# Plan\n- [x] one\n- [~] two\n- [ ] three\n- [ ] four blocked by keys\n",
        )
        .unwrap();
        fs::create_dir_all(r.join("archive")).unwrap();
        fs::write(r.join("archive/OLD_ROADMAP.md"), "- [ ] ignored\n").unwrap();
        fs::write(r.join("a.rs"), "// TODO: wire this up\nfn main(){}\n").unwrap();
        git(r, &["add", "."]);
        git(
            r,
            &[
                "commit",
                "-q",
                "-m",
                "init\n\nCo-Authored-By: Claude <noreply@anthropic.com>",
            ],
        );
        git(r, &["checkout", "-q", "-b", "feat/x"]);
        fs::write(r.join("b.txt"), "x").unwrap();
        git(r, &["add", "."]);
        git(r, &["commit", "-q", "-m", "feat"]);

        let p = scan_project(r.to_str().unwrap(), &ScanOptions { use_gh: false }).unwrap();
        assert!(p.agentic);
        assert!(p.signals.iter().any(|s| s == "CLAUDE.md"));
        assert!(p.signals.iter().any(|s| s.contains("co-authored")));
        assert_eq!(
            p.counts,
            Counts {
                done: 1,
                partial: 1,
                todo: 1,
                blocked: 1
            }
        );
        assert_eq!(p.percent, 38);
        assert_eq!(p.sources, vec!["ROADMAP.md".to_string()]);
        assert_eq!(p.code_todo_total, 1);
        assert_eq!(p.code_todos[0].text, "wire this up");
        assert_eq!(p.default_branch.as_deref(), Some("main"));
        let b = p.branches.iter().find(|b| b.name == "feat/x").unwrap();
        assert_eq!((b.ahead, b.status.as_str()), (1, "active"));
        assert_eq!(p.gh, "off");
    }

    #[test]
    fn spec_folders_count_even_without_a_tracker_name() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path().join("proj");
        fs::create_dir_all(r.join("docs/specs")).unwrap();
        fs::create_dir_all(r.join("docs/other")).unwrap();
        fs::write(r.join("docs/specs/core-split.md"), "# Core split\n\nStatus: phases 1-5 done, publishing the mod is not done\n\n## Phasing\n\n1. Extract the crate\n2. Publish the mod\n\n## Open questions\n\n- Which license?\n").unwrap();
        fs::write(
            r.join("docs/other/notes.md"),
            "# Notes\n\n- not a tracker\n",
        )
        .unwrap();
        let p = scan_project(r.to_str().unwrap(), &ScanOptions { use_gh: false }).unwrap();
        assert_eq!(p.sources, vec!["docs/specs/core-split.md".to_string()]);
        let by = |k: Kind| p.items.iter().filter(|i| i.kind == k).count();
        assert_eq!(by(Kind::Spec), 1);
        assert_eq!(
            p.items
                .iter()
                .filter(|i| i.state == State::Blocked && i.text == "Which license?")
                .count(),
            1
        );
        assert!(p
            .items
            .iter()
            .any(|i| i.text == "Publish the mod" && i.state == State::Todo));
        // the Status summary is not work; the phases and the open question are
        assert!(!p
            .queue
            .ready
            .iter()
            .any(|e| p.items.iter().any(|i| i.id == e.id && i.kind == Kind::Spec)));
        assert!(
            p.queue.ready.len() == 2 && p.queue.on_hold.len() == 1,
            "{:?}",
            p.queue
        );
    }

    #[test]
    fn long_issue_titles_and_code_comments_keep_their_whole_text() {
        let title = format!("{}TAIL", "word ".repeat(60));
        let v = serde_json::json!([{"number":1,"title":title,"state":"OPEN","stateReason":"","labels":[]}]);
        let out = issue_items(&v, &[]);
        assert!(out[0].text.ends_with('…'));
        assert_eq!(out[0].full_text.as_deref(), Some(title.as_str()));

        let t = tempfile::tempdir().unwrap();
        let git = |a: &[&str]| {
            assert!(std::process::Command::new("git")
                .args(a)
                .current_dir(t.path())
                .output()
                .unwrap()
                .status
                .success())
        };
        git(&["init", "-q"]);
        // the marker is split so this file is not itself read as a to-do
        std::fs::write(
            t.path().join("a.rs"),
            format!("// {}: {title}\n", ["TO", "DO"].concat()),
        )
        .unwrap();
        git(&["add", "a.rs"]);
        let mut p = Project::default();
        read_code_todos(t.path(), &mut p);
        assert!(p.code_todos[0].text.ends_with('…'));
        assert_eq!(p.code_todos[0].full_text.as_deref(), Some(title.as_str()));
    }

    #[test]
    fn issues_become_read_only_items() {
        let v: serde_json::Value = serde_json::from_str(r#"[
          {"number":1,"title":"Add export","state":"OPEN","stateReason":"","labels":[]},
          {"number":2,"title":"Needs keys","state":"OPEN","stateReason":"","labels":[{"name":"Blocked"}]},
          {"number":3,"title":"Sync engine","state":"OPEN","stateReason":"","labels":[{"name":"in-progress"}]},
          {"number":4,"title":"Fix login","state":"OPEN","stateReason":"","labels":[]},
          {"number":5,"title":"Shipped thing","state":"CLOSED","stateReason":"COMPLETED","labels":[]},
          {"number":6,"title":"Won't do","state":"CLOSED","stateReason":"NOT_PLANNED","labels":[]},
          {"number":0,"title":"bad","state":"OPEN","labels":[]}
        ]"#).unwrap();
        let it = issue_items(&v, &[4]);
        let st: Vec<(String, State)> = it.iter().map(|i| (i.text.clone(), i.state)).collect();
        assert_eq!(
            st,
            vec![
                ("Add export".into(), State::Todo),
                ("Needs keys".into(), State::Blocked),
                ("Sync engine".into(), State::Partial),
                ("Fix login".into(), State::Partial),
                ("Shipped thing".into(), State::Done)
            ]
        );
        assert!(it
            .iter()
            .all(|i| i.kind == Kind::Issue && i.file.starts_with("GitHub issue #")));
        // never in a run queue
        let mut p = scan_project(
            t_empty().path().to_str().unwrap(),
            &ScanOptions { use_gh: false },
        )
        .unwrap();
        p.items = it;
        for (n, i) in p.items.iter_mut().enumerate() {
            i.id = format!("i{n}");
        }
        let q = crate::queue::build_queue(&p);
        assert!(q.ready.is_empty() && q.on_hold.is_empty());
    }

    fn t_empty() -> tempfile::TempDir {
        let t = tempfile::tempdir().unwrap();
        fs::create_dir_all(t.path().join(".git")).unwrap();
        t
    }

    #[test]
    fn github_only_folder_is_a_project() {
        let t = tempfile::tempdir().unwrap();
        fs::create_dir_all(t.path().join(".github")).unwrap();
        fs::write(t.path().join("TODO.md"), "- do it\n").unwrap();
        let p = scan_project(t.path().to_str().unwrap(), &ScanOptions { use_gh: false }).unwrap();
        assert!(!p.git && p.github_dir && !p.agentic);
        assert_eq!(p.counts.todo, 1);
    }

    #[test]
    fn manifest_kinds_keep_owner_and_procedure_rows_out_of_progress() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path();
        git(r, &["init", "-q", "-b", "main"]);
        fs::create_dir_all(r.join(".agentic")).unwrap();
        fs::create_dir_all(r.join("docs")).unwrap();
        fs::write(
            r.join(".agentic/project.toml"),
            "schema = 1\norg = \"acme\"\n[[trackers]]\npath = \"OWNER_ACTIONS.md\"\nkind = \"owner\"\n[[trackers]]\npath = \"docs/RELEASE_CHECKLIST.md\"\nkind = \"procedure\"\n[[trackers]]\npath = \"CLAIMS.md\"\nkind = \"in-flight\"\n[[trackers]]\npath = \"../outside.md\"\nkind = \"owner\"\n",
        )
        .unwrap();
        // the escaping path makes the whole manifest invalid, so first check that nothing is read from it
        fs::write(
            r.join("OWNER_ACTIONS.md"),
            "- [ ] Q54 Decide pricing\n- [x] Q50 Sign the lease\n",
        )
        .unwrap();
        let p = scan_project(r.to_str().unwrap(), &ScanOptions { use_gh: false }).unwrap();
        assert!(matches!(
            p.manifest,
            crate::manifest::ManifestState::Invalid(_)
        ));
        assert!(p.tracked.is_empty());

        fs::write(
            r.join(".agentic/project.toml"),
            "schema = 1\norg = \"acme\"\n[[trackers]]\npath = \"OWNER_ACTIONS.md\"\nkind = \"owner\"\n[[trackers]]\npath = \"docs/RELEASE_CHECKLIST.md\"\nkind = \"procedure\"\n[[trackers]]\npath = \"CLAIMS.md\"\nkind = \"in-flight\"\n",
        )
        .unwrap();
        fs::write(
            r.join("docs/RELEASE_CHECKLIST.md"),
            "- [ ] Tag the release\n- [ ] Publish notes\n",
        )
        .unwrap();
        fs::write(
            r.join("CLAIMS.md"),
            "## Active\n| Branch | Surface |\n|---|---|\n| queue/a | parse.rs |\n",
        )
        .unwrap();
        // no roadmap anywhere: No tracker, not 0%
        let p = scan_project(r.to_str().unwrap(), &ScanOptions { use_gh: false }).unwrap();
        assert!(matches!(
            p.manifest,
            crate::manifest::ManifestState::Valid(_)
        ));
        assert!(p.items.is_empty() && p.no_tracker);
        let kinds: Vec<_> = p.tracked.iter().map(|t| t.kind).collect();
        use crate::manifest::TrackerKind as K;
        assert_eq!(
            kinds,
            vec![K::Owner, K::Owner, K::Procedure, K::Procedure, K::InFlight]
        );
        assert_eq!(p.tracked[0].item.row_id.as_deref(), Some("Q54"));
        assert_eq!(p.tracked[4].item.state, State::Partial);
        assert_eq!(p.percent, 0);

        // a roadmap alongside: only it counts toward progress; the checklist's open rows stay out of the queue
        fs::write(r.join("ROADMAP.md"), "- [x] Build it\n- [ ] Ship it\n").unwrap();
        let p = scan_project(r.to_str().unwrap(), &ScanOptions { use_gh: false }).unwrap();
        assert!(!p.no_tracker);
        assert_eq!(p.counts.total(), 2);
        assert_eq!(p.percent, 50);
        assert!(p.queue.ready.iter().all(|q| p
            .items
            .iter()
            .find(|i| i.id == q.id)
            .is_some_and(|i| !i.text.contains("Tag the release"))));
        // the manifest wins over the name rule: a checklist file is not also read as a roadmap
        assert!(!p
            .items
            .iter()
            .any(|i| i.file == "docs/RELEASE_CHECKLIST.md"));
    }

    #[test]
    fn logs_are_read_by_name_or_by_manifest_and_never_count_as_work() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("p");
        fs::create_dir_all(root.join(".github")).unwrap();
        fs::write(root.join("ROADMAP.md"), "- [ ] A1 work\n").unwrap();
        fs::write(
            root.join("RISKS.md"),
            "| Risk | Status |\n|--|--|\n| Leaks | open |\n",
        )
        .unwrap();
        fs::write(
            root.join("DECISIONS.md"),
            "- [x] Q1 Use Rust\n- [ ] Q2 Host?\n",
        )
        .unwrap();
        let p = scan_with(&root.to_string_lossy(), Github::Off).unwrap();
        assert_eq!((p.items.len(), p.tracked.len(), p.log.len()), (1, 0, 3));
        assert!(watched_files(&root).contains(&"RISKS.md".to_string()));
        assert!(p.sources.contains(&"RISKS.md".to_string()));

        // declared: the open decision is also something the owner has to do, the open risk is not
        fs::create_dir_all(root.join(".agentic")).unwrap();
        fs::write(
            root.join(".agentic/project.toml"),
            "schema = 1\n[[trackers]]\npath = \"DECISIONS.md\"\nkind = \"decisions\"\n[[trackers]]\npath = \"RISKS.md\"\nkind = \"risks\"\n",
        )
        .unwrap();
        let p = scan_with(&root.to_string_lossy(), Github::Off).unwrap();
        assert_eq!((p.items.len(), p.tracked.len(), p.log.len()), (1, 3, 3));
        let asked = crate::org::needs_you(&[&p]);
        assert_eq!(asked.len(), 1);
        let shut = crate::share::redact(&p);
        let text = serde_json::to_string(&shut.log).unwrap();
        assert!(!text.contains("Rust") && !text.contains("Leaks"), "{text}");
    }

    #[test]
    fn goals_are_no_work_and_are_tied_to_the_items_that_name_them() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("p");
        fs::create_dir_all(root.join(".github")).unwrap();
        fs::write(
            root.join("ROADMAP.md"),
            "- [x] A1 Cache (G1)\n- [ ] A2 For G9\n- [ ] A3 Other\n",
        )
        .unwrap();
        let scan = || scan_with(&root.to_string_lossy(), Github::Off).unwrap();
        let before = scan();
        assert_eq!(before.goals, Default::default());
        fs::write(
            root.join("GOALS.md"),
            "- [ ] G1 Starts fast. Check: under 1 s\n",
        )
        .unwrap();
        let p = scan();
        assert_eq!(
            (p.items.len(), p.tracked.len(), p.percent),
            (3, 0, before.percent)
        );
        assert_eq!((p.goals.cited.len(), p.goals.unknown.len()), (1, 1));
        assert!(watched_files(&root).contains(&"GOALS.md".to_string()));
        // declared elsewhere, and not as rows a person has to act on
        fs::create_dir_all(root.join(".agentic")).unwrap();
        fs::rename(root.join("GOALS.md"), root.join("AIMS.md")).unwrap();
        fs::write(
            root.join(".agentic/project.toml"),
            "schema = 1\n[[trackers]]\npath = \"AIMS.md\"\nkind = \"goals\"\n",
        )
        .unwrap();
        let p = scan();
        assert_eq!(
            (p.goals.list.len(), p.tracked.len(), p.items.len()),
            (1, 0, 3)
        );
        let shut = serde_json::to_string(&crate::share::redact(&p).goals).unwrap();
        assert!(!shut.contains("fast") && !shut.contains("under"), "{shut}");
        assert!(shut.contains("G1"));
    }
}
