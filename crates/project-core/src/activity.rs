//! Which coding agent works where: the metadata of a repository's pull requests, commits and branches, classified with
//! [`crate::agents`] and counted per agent (spec: docs/specs/lead-runner.md, sections 4.7 and 6).
//!
//! Read-only like the rest of the crate: `git` query commands, and `gh api --method GET` with fixed endpoints and an argv
//! array (no shell). Commit messages and pull request bodies are read only to look for the signals; neither is kept.
//! The result is for reporting and **never grants trust** (see [`crate::agents`]).

use crate::agents::{
    classify, roll_up, Account, Agent, Attribution, Classification, Confidence, Kind, Role,
    Signals, Trailer,
};
use crate::git::{self, find_bin};
use crate::model::{Item, Project, State};
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::Mutex;
use std::time::Instant;

/// Pull requests read per repository, most recently updated first.
pub const MAX_PULLS: usize = 30;
/// Commits read from the local branches.
pub const MAX_LOCAL_COMMITS: usize = 300;
/// Commits read per pull request (one page).
const MAX_PULL_COMMITS: usize = 100;
const TIMEOUT_SECS: u64 = 12;
const WORKERS: usize = 4;

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum PullState {
    Open,
    Merged,
    /// Closed without being merged.
    Abandoned,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PullRecord {
    pub number: u32,
    /// Text from the repository: callers withhold it for a private one.
    pub title: String,
    pub branch: String,
    pub url: String,
    pub state: PullState,
    pub commits: usize,
    /// False when the commits could not be read, so the attribution may be missing signals.
    pub commits_read: bool,
    /// From the first commit to the merge.
    pub lead_time_secs: Option<i64>,
    /// The pull request's own signals and its commits', rolled up.
    pub agents: Vec<Attribution>,
    pub conflict: bool,
}

/// What one agent did in one repository.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AgentSummary {
    pub agent: Agent,
    /// `authored` when it made anything here, else `involved`.
    pub role: Role,
    /// The strongest claim for that role.
    pub confidence: Confidence,
    /// Pull requests it authored: `open` + `merged` + `abandoned`.
    pub pulls_opened: u32,
    pub pulls_open: u32,
    pub pulls_merged: u32,
    pub pulls_abandoned: u32,
    /// Pull requests it took part in without authoring.
    pub pulls_involved: u32,
    pub commits: u32,
    /// Branches with no listed pull request.
    pub branches: u32,
    /// Median over its merged pull requests.
    pub lead_time_secs: Option<i64>,
    /// Finished roadmap rows that cite one of its merged pull requests.
    pub items_delivered: u32,
}

/// Records with no agent signal. Unknown, not "a person".
#[derive(Serialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Unknown {
    pub pulls: u32,
    pub commits: u32,
    pub branches: u32,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RepoActivity {
    /// `ok` | `partial` | `off` | `no-remote` | `no-gh` | `remote-only` | `error: ...`
    pub github: String,
    pub agents: Vec<AgentSummary>,
    pub pulls: Vec<PullRecord>,
    pub unknown: Unknown,
    /// Records where the signals name more than one author.
    pub conflicts: u32,
    /// More pull requests or commits exist than were read.
    pub limited: bool,
}

impl RepoActivity {
    /// Did GitHub answer as fully as it was asked? A partial or failed read is worth asking again.
    pub fn complete(&self) -> bool {
        self.github != "partial" && !self.github.starts_with("error")
    }
}

#[derive(Debug, Default)]
struct CommitRecord {
    sha: String,
    /// Seconds since the Unix epoch.
    time: Option<i64>,
    signals: Signals,
}

struct RawPull {
    record: PullRecord,
    signals: Signals,
    merge_sha: Option<String>,
    merged_at: Option<i64>,
    commits: Vec<CommitRecord>,
}

/// `YYYY-MM-DDTHH:MM:SSZ` (the form GitHub gives) as seconds since the Unix epoch.
fn parse_iso(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() != 20 || b[19] != b'Z' || b[10] != b'T' {
        return None;
    }
    let n = |from: usize, to: usize| s.get(from..to)?.parse::<i64>().ok();
    let (y, m, d) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
    let y = y - i64::from(m <= 2);
    let (era, yoe) = (y.div_euclid(400), y.rem_euclid(400));
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    Some(days * 86_400 + n(11, 13)? * 3600 + n(14, 16)? * 60 + n(17, 19)?)
}

/// The `Key: Name <email>` lines of the last paragraph.
fn trailers(message: &str) -> Vec<Trailer> {
    let lines: Vec<&str> = message.trim_end().lines().collect();
    let start = lines
        .iter()
        .rposition(|l| l.trim().is_empty())
        .map(|i| i + 1)
        // a message that is one paragraph is all subject
        .unwrap_or(lines.len());
    lines[start..]
        .iter()
        .filter_map(|line| {
            let (key, value) = line.split_once(':')?;
            if key.is_empty() || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
                return None;
            }
            let value = value.trim();
            let (name, email) = match value.split_once('<') {
                Some((n, rest)) => (n.trim(), rest.split('>').next()),
                None => (value, None),
            };
            Some(Trailer {
                key: key.to_string(),
                name: Some(name.to_string()).filter(|n| !n.is_empty()),
                email: email.map(str::to_string),
            })
        })
        .collect()
}

/// Set the flags read from free text. The text itself is not kept.
fn text_flags(s: &mut Signals, text: &str) {
    // only a line of its own: a sentence that mentions the footer is not the footer
    s.has_generated_footer = text.lines().any(|l| {
        let l = l.trim_start_matches(|c: char| !c.is_ascii_alphanumeric());
        l.starts_with("Generated with [Claude Code](")
            || l.trim_end() == "Generated with Claude Code"
    });
    s.has_session_link = text.contains("https://claude.ai/code/session_");
    s.has_cursor_link = text.contains("https://cursor.com/agents/")
        || text.contains("https://cursor.com/background-agent");
}

fn commit_signals(message: &str) -> Signals {
    let mut s = Signals {
        trailers: trailers(message),
        ..Signals::default()
    };
    text_flags(&mut s, message);
    s
}

fn account(v: &Value) -> Option<Account> {
    Some(Account {
        login: Some(v["login"].as_str()?.to_string()),
        account_type: v["type"].as_str().unwrap_or("").to_string(),
    })
}

fn text(v: &Value) -> Option<String> {
    v.as_str().filter(|s| !s.is_empty()).map(str::to_string)
}

/// The commits of the local and remote-tracking branches.
fn local_commits(root: &Path) -> Vec<CommitRecord> {
    let limit = MAX_LOCAL_COMMITS.to_string();
    let Ok(out) = git::run(
        root,
        &[
            "log",
            "--branches",
            "--remotes",
            "-n",
            &limit,
            "--no-show-signature",
            "--format=%x00%H%x1f%ae%x1f%ce%x1f%ct%x1f%B",
        ],
    ) else {
        return vec![];
    };
    out.split('\0')
        .filter_map(|entry| {
            let mut f = entry.splitn(5, '\u{1f}');
            let (sha, author, committer, time, message) =
                (f.next()?, f.next()?, f.next()?, f.next()?, f.next()?);
            let mut signals = commit_signals(message);
            signals.author_email = Some(author.to_string());
            signals.committer_email = Some(committer.to_string());
            Some(CommitRecord {
                sha: sha.to_string(),
                time: time.parse().ok(),
                signals,
            })
        })
        .collect()
}

/// Names of the local and remote-tracking branches, without the default ones.
fn local_branches(root: &Path) -> Vec<String> {
    let default = git::run(
        root,
        &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"],
    )
    .map(|s| s.trim().trim_start_matches("origin/").to_string())
    .unwrap_or_default();
    let Ok(out) = git::run(
        root,
        &[
            "for-each-ref",
            "--format=%(refname)",
            "refs/heads",
            "refs/remotes",
        ],
    ) else {
        return vec![];
    };
    let mut names: Vec<String> = out
        .lines()
        .filter_map(|r| {
            r.strip_prefix("refs/heads/").or_else(|| {
                r.strip_prefix("refs/remotes/")?
                    .split_once('/')
                    .map(|(_, b)| b)
            })
        })
        .filter(|b| {
            ![
                "HEAD",
                "main",
                "master",
                "trunk",
                "develop",
                default.as_str(),
            ]
            .contains(b)
        })
        .map(str::to_string)
        .collect();
    names.sort();
    names.dedup();
    names
}

/// `owner/name` of the `origin` remote, safe to put in an API path.
fn slug(root: &Path) -> Option<String> {
    let url = git::run(root, &["remote", "get-url", "origin"]).ok()?;
    let slug = crate::links::remote_slug(&url)?;
    slug.split('/')
        .all(|part| part != "." && part != "..")
        .then_some(slug)
}

type Fetch<'a> = dyn Fn(&str) -> Result<String, String> + Sync + 'a;

fn get_list(fetch: &Fetch, endpoint: &str) -> Result<Vec<Value>, String> {
    let out = fetch(endpoint)?;
    match serde_json::from_str(&out) {
        Ok(Value::Array(a)) => Ok(a),
        _ => Err("unexpected response".into()),
    }
}

fn pull_commit(v: &Value) -> Option<CommitRecord> {
    let mut signals = commit_signals(v["commit"]["message"].as_str().unwrap_or(""));
    signals.author = account(&v["author"]);
    signals.committer = account(&v["committer"]);
    signals.author_email = text(&v["commit"]["author"]["email"]);
    signals.committer_email = text(&v["commit"]["committer"]["email"]);
    Some(CommitRecord {
        sha: v["sha"].as_str()?.to_string(),
        time: v["commit"]["author"]["date"].as_str().and_then(parse_iso),
        signals,
    })
}

fn raw_pull(v: &Value, apps: &HashMap<u32, String>) -> Option<RawPull> {
    let number = u32::try_from(v["number"].as_u64()?).ok()?;
    let merged_at = v["merged_at"].as_str().and_then(parse_iso);
    let state = if !v["merged_at"].is_null() {
        PullState::Merged
    } else if v["state"].as_str() == Some("open") {
        PullState::Open
    } else {
        PullState::Abandoned
    };
    let branch = v["head"]["ref"].as_str().unwrap_or("").to_string();
    let mut signals = Signals {
        author: account(&v["user"]),
        branch: Some(branch.clone()),
        app_slug: apps.get(&number).cloned(),
        ..Signals::default()
    };
    text_flags(&mut signals, v["body"].as_str().unwrap_or(""));
    Some(RawPull {
        record: PullRecord {
            number,
            title: v["title"].as_str().unwrap_or("").to_string(),
            branch,
            url: v["html_url"].as_str().unwrap_or("").to_string(),
            state,
            commits: 0,
            commits_read: false,
            lead_time_secs: None,
            agents: vec![],
            conflict: false,
        },
        signals,
        // for an open pull request this is GitHub's test merge, which is on no branch
        merge_sha: merged_at.and_then(|_| text(&v["merge_commit_sha"])),
        merged_at,
        commits: vec![],
    })
}

/// The pull requests and their commits, and whether everything asked for was answered and whether more exists.
fn github_pulls(
    fetch: &Fetch,
    slug: &str,
    deadline: Option<Instant>,
) -> Result<(Vec<RawPull>, bool, bool), String> {
    let list = get_list(
        fetch,
        &format!("repos/{slug}/pulls?state=all&sort=updated&direction=desc&per_page={MAX_PULLS}"),
    )?;
    let mut complete = true;
    let mut limited = list.len() >= MAX_PULLS;
    // only the issue list says which app a pull request was made through
    let mut apps = HashMap::new();
    match get_list(
        fetch,
        &format!("repos/{slug}/issues?state=all&sort=updated&direction=desc&per_page=100"),
    ) {
        Ok(issues) => {
            for i in issues.iter().filter(|i| !i["pull_request"].is_null()) {
                if let (Some(n), Some(app)) = (
                    i["number"].as_u64().and_then(|n| u32::try_from(n).ok()),
                    text(&i["performed_via_github_app"]["slug"]),
                ) {
                    apps.insert(n, app);
                }
            }
        }
        Err(_) => complete = false,
    }
    let pulls: Vec<RawPull> = list.iter().filter_map(|v| raw_pull(v, &apps)).collect();
    let queue = Mutex::new(
        pulls
            .iter()
            .map(|p| p.record.number)
            .enumerate()
            .collect::<Vec<_>>(),
    );
    let read = Mutex::new(HashMap::new());
    std::thread::scope(|s| {
        for _ in 0..WORKERS {
            s.spawn(|| loop {
                let Some((i, n)) = queue.lock().unwrap().pop() else {
                    break;
                };
                if deadline.is_some_and(|d| Instant::now() >= d) {
                    break;
                }
                let ep = format!("repos/{slug}/pulls/{n}/commits?per_page={MAX_PULL_COMMITS}");
                if let Ok(rows) = get_list(fetch, &ep) {
                    read.lock().unwrap().insert(i, rows);
                }
            });
        }
    });
    let mut read = read.into_inner().unwrap();
    let pulls = pulls
        .into_iter()
        .enumerate()
        .map(|(i, mut p)| {
            match read.remove(&i) {
                Some(rows) => {
                    limited |= rows.len() >= MAX_PULL_COMMITS;
                    p.commits = rows.iter().filter_map(pull_commit).collect();
                    p.record.commits_read = true;
                }
                None => complete = false,
            }
            p
        })
        .collect();
    Ok((pulls, complete, limited))
}

/// The activity of one repository. `use_gh` off, or no GitHub remote, leaves the local commits and branches. Past `deadline`
/// nothing more is asked of GitHub and the answer says `partial`.
pub fn read(p: &Project, use_gh: bool, deadline: Option<Instant>) -> RepoActivity {
    let root = Path::new(&p.path);
    let gh = find_bin("gh");
    let fetch = |endpoint: &str| match &gh {
        Some(gh) => git::run_timeout(
            gh,
            root,
            &["api", "--method", "GET", endpoint],
            TIMEOUT_SECS,
        ),
        None => Err("gh not found".into()),
    };
    let off = if p.remote_only {
        Some("remote-only")
    } else if !use_gh {
        Some("off")
    } else if gh.is_none() {
        Some("no-gh")
    } else if deadline.is_some_and(|d| Instant::now() >= d) {
        // the call's time is spent: ask nothing more for this repository
        Some("partial")
    } else {
        None
    };
    read_with(p, off, deadline, &fetch)
}

fn read_with(
    p: &Project,
    off: Option<&str>,
    deadline: Option<Instant>,
    fetch: &Fetch,
) -> RepoActivity {
    let root = Path::new(&p.path);
    // a repository that is not checked out has no folder, so nothing is run for it
    let local = !p.remote_only && p.git;
    let (mut pulls, mut limited) = (vec![], false);
    let github = match (off, local.then(|| slug(root)).flatten()) {
        (Some(why), _) => why.to_string(),
        (None, None) => "no-remote".to_string(),
        (None, Some(slug)) => match github_pulls(fetch, &slug, deadline) {
            Ok((found, complete, more)) => {
                pulls = found;
                limited = more;
                if complete { "ok" } else { "partial" }.to_string()
            }
            Err(e) => format!("error: {e}"),
        },
    };
    let (commits, branches) = if local {
        (local_commits(root), local_branches(root))
    } else {
        (vec![], vec![])
    };
    limited |= commits.len() >= MAX_LOCAL_COMMITS;
    assemble(&p.items, github, limited, pulls, commits, branches)
}

#[derive(Default)]
struct Tally {
    authored: Option<Confidence>,
    involved: Option<Confidence>,
    open: u32,
    merged: u32,
    abandoned: u32,
    pulls_involved: u32,
    commits: u32,
    branches: u32,
    lead: Vec<i64>,
    delivered: HashSet<usize>,
}

impl Tally {
    fn claim(&mut self, a: &Attribution) {
        let best = match a.role {
            Role::Authored => &mut self.authored,
            Role::Involved => &mut self.involved,
        };
        *best = (*best).max(Some(a.confidence));
    }
}

fn median(v: &mut [i64]) -> Option<i64> {
    v.sort_unstable();
    let n = v.len();
    (n > 0).then(|| (v[(n - 1) / 2] + v[n / 2]) / 2)
}

fn assemble(
    items: &[Item],
    github: String,
    limited: bool,
    pulls: Vec<RawPull>,
    commits: Vec<CommitRecord>,
    branches: Vec<String>,
) -> RepoActivity {
    let mut by: BTreeMap<Agent, Tally> = BTreeMap::new();
    let mut unknown = Unknown::default();
    let mut conflicts = 0;
    let mut seen: HashSet<String> = HashSet::new();
    let mut heads: HashSet<String> = HashSet::new();
    let mut records = vec![];
    // one commit counts once, however many pull requests carry it
    let mut count_commit = |by: &mut BTreeMap<Agent, Tally>, c: &Classification| {
        if c.agents.is_empty() {
            unknown.commits += 1;
        }
        for a in &c.agents {
            let t = by.entry(a.agent).or_default();
            t.claim(a);
            t.commits += u32::from(a.role == Role::Authored);
        }
    };
    let mut unknown_pulls = 0;
    for raw in pulls {
        let mut record = raw.record;
        heads.insert(record.branch.clone());
        let mut parts = vec![classify(Kind::PullRequest, &raw.signals)];
        for c in &raw.commits {
            let found = classify(Kind::Commit, &c.signals);
            if seen.insert(c.sha.clone()) {
                count_commit(&mut by, &found);
                conflicts += u32::from(found.conflict);
            }
            parts.push(found);
        }
        seen.extend(raw.merge_sha);
        let all = roll_up(&parts);
        record.commits = raw.commits.len();
        record.lead_time_secs = raw
            .merged_at
            .zip(raw.commits.iter().filter_map(|c| c.time).min())
            .map(|(merged, first)| (merged - first).max(0));
        if all.agents.is_empty() {
            unknown_pulls += 1;
        }
        conflicts += u32::from(all.conflict);
        for a in &all.agents {
            let t = by.entry(a.agent).or_default();
            t.claim(a);
            if a.role == Role::Involved {
                t.pulls_involved += 1;
                continue;
            }
            match record.state {
                PullState::Open => t.open += 1,
                PullState::Abandoned => t.abandoned += 1,
                PullState::Merged => {
                    t.merged += 1;
                    t.lead.extend(record.lead_time_secs);
                    t.delivered.extend(
                        items
                            .iter()
                            .enumerate()
                            .filter(|(_, i)| {
                                i.state == State::Done && i.refs.contains(&record.number)
                            })
                            .map(|(n, _)| n),
                    );
                }
            }
        }
        record.agents = all.agents;
        record.conflict = all.conflict;
        records.push(record);
    }
    for c in commits {
        if seen.insert(c.sha.clone()) {
            let found = classify(Kind::Commit, &c.signals);
            conflicts += u32::from(found.conflict);
            count_commit(&mut by, &found);
        }
    }
    unknown.pulls = unknown_pulls;
    for branch in branches.into_iter().filter(|b| !heads.contains(b)) {
        let found = classify(
            Kind::Branch,
            &Signals {
                branch: Some(branch),
                ..Signals::default()
            },
        );
        if found.agents.is_empty() {
            unknown.branches += 1;
        }
        for a in &found.agents {
            let t = by.entry(a.agent).or_default();
            t.claim(a);
            t.branches += 1;
        }
    }
    let mut agents: Vec<AgentSummary> = by
        .into_iter()
        .filter_map(|(agent, mut t)| {
            let (role, confidence) = match (t.authored, t.involved) {
                (Some(c), _) => (Role::Authored, c),
                (None, Some(c)) => (Role::Involved, c),
                (None, None) => return None,
            };
            Some(AgentSummary {
                agent,
                role,
                confidence,
                pulls_opened: t.open + t.merged + t.abandoned,
                pulls_open: t.open,
                pulls_merged: t.merged,
                pulls_abandoned: t.abandoned,
                pulls_involved: t.pulls_involved,
                commits: t.commits,
                branches: t.branches,
                lead_time_secs: median(&mut t.lead),
                items_delivered: t.delivered.len() as u32,
            })
        })
        .collect();
    agents.sort_by_key(|a| std::cmp::Reverse((a.role, a.pulls_opened, a.commits)));
    RepoActivity {
        github,
        agents,
        pulls: records,
        unknown,
        conflicts,
        limited,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::process::Command;

    fn git(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@example.invalid",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}");
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    const CLAUDE: &str = "Co-Authored-By: Claude Sonnet 5.6 <noreply@anthropic.com>";

    fn repo() -> (tempfile::TempDir, Project) {
        let t = tempfile::tempdir().unwrap();
        let r = t.path();
        git(r, &["init", "-q", "-b", "main"]);
        git(r, &["commit", "-q", "--allow-empty", "-m", "by hand"]);
        git(
            r,
            &[
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                &format!("helped\n\n{CLAUDE}"),
            ],
        );
        git(r, &["branch", "cursor/thing"]);
        git(r, &["branch", "feature"]);
        git(
            r,
            &[
                "remote",
                "add",
                "origin",
                "https://github.com/example/repo.git",
            ],
        );
        let p = Project {
            path: r.to_string_lossy().into_owned(),
            git: true,
            ..Default::default()
        };
        (t, p)
    }

    fn done(refs: Vec<u32>) -> Item {
        Item {
            id: "i0".into(),
            text: "row".into(),
            state: State::Done,
            kind: crate::model::Kind::Checkbox,
            file: "ROADMAP.md".into(),
            line: 1,
            section: String::new(),
            refs,
            tag: None,
            hash: String::new(),
            row_id: None,
        }
    }

    fn fake(endpoint: &str) -> Result<String, String> {
        assert!(endpoint.starts_with("repos/example/repo/"), "{endpoint}");
        let pull = |n: u32, state: &str, merged: Option<&str>, branch: &str, body: &str| {
            json!({ "number": n, "state": state, "merged_at": merged, "title": format!("title {n}"), "body": body,
                    "html_url": format!("https://github.com/example/repo/pull/{n}"), "head": { "ref": branch },
                    "user": { "login": "someone", "type": "User" }, "merge_commit_sha": "m1" })
        };
        let commit = |sha: &str, message: String| {
            json!({ "sha": sha, "author": { "login": "someone", "type": "User" }, "committer": null,
                    "commit": { "message": message, "author": { "email": "a@example.invalid", "date": "2026-01-01T00:00:00Z" }, "committer": {} } })
        };
        let v = if endpoint.contains("/issues?") {
            json!([{ "number": 3, "pull_request": {}, "performed_via_github_app": { "slug": "cursor" } }])
        } else if endpoint.contains("/pulls?") {
            json!([
                pull(1, "closed", Some("2026-01-01T02:00:00Z"), "work", ""),
                pull(2, "closed", None, "claude/x", ""),
                pull(3, "open", None, "plain", ""),
                pull(
                    4,
                    "open",
                    None,
                    "other",
                    "It mentions Generated with Claude Code in passing."
                ),
            ])
        } else if endpoint.contains("/pulls/1/") {
            json!([
                commit("a1", format!("work\n\n{CLAUDE}")),
                commit("a2", "more".into())
            ])
        } else {
            json!([])
        };
        Ok(v.to_string())
    }

    #[test]
    fn commits_roll_up_into_their_pull_request_and_agents_are_counted() {
        let (_t, mut p) = repo();
        p.items = vec![done(vec![1]), done(vec![2])];
        let a = read_with(&p, None, None, &fake);
        assert_eq!(a.github, "ok");
        let claude = a.agents.iter().find(|x| x.agent == Agent::Claude).unwrap();
        assert_eq!(
            (claude.role, claude.confidence),
            (Role::Authored, Confidence::High),
            "the commit trailer is stronger than the claude/ branch"
        );
        assert_eq!(
            (
                claude.pulls_opened,
                claude.pulls_merged,
                claude.pulls_abandoned
            ),
            (2, 1, 1),
            "#1 by its commit, #2 by its branch"
        );
        assert_eq!(claude.lead_time_secs, Some(7200));
        assert_eq!(
            claude.items_delivered, 1,
            "only the merged pull request delivers"
        );
        assert_eq!(claude.commits, 2, "one in #1 and one local");
        let cursor = a.agents.iter().find(|x| x.agent == Agent::Cursor).unwrap();
        assert_eq!((cursor.pulls_open, cursor.branches), (1, 1));
        assert_eq!(
            a.unknown.pulls, 1,
            "a mention of the footer is not the footer"
        );
        assert_eq!(a.unknown.branches, 1, "feature");
        assert_eq!(a.unknown.commits, 2, "a2 and the hand-made local commit");
        assert_eq!(a.pulls[0].commits, 2);
    }

    #[test]
    fn a_failed_read_keeps_the_local_signals_and_says_so() {
        let (_t, p) = repo();
        let a = read_with(&p, None, None, &|_| Err("HTTP 404".into()));
        assert_eq!(a.github, "error: HTTP 404");
        assert!(!a.complete());
        assert!(a
            .agents
            .iter()
            .any(|x| x.agent == Agent::Claude && x.commits == 1));
        assert!(a
            .agents
            .iter()
            .any(|x| x.agent == Agent::Cursor && x.branches == 1));
        // past the deadline the list is kept and the commits are not asked for
        let late = read_with(&p, None, Some(Instant::now()), &fake);
        assert_eq!(late.github, "partial");
        assert!(late.pulls.iter().all(|x| !x.commits_read));
    }

    #[test]
    fn gh_is_not_asked_when_off_or_without_a_folder() {
        let (_t, mut p) = repo();
        let never = |_: &str| -> Result<String, String> { panic!("gh was asked") };
        assert_eq!(read_with(&p, Some("off"), None, &never).github, "off");
        p.remote_only = true;
        let a = read_with(&p, Some("remote-only"), None, &never);
        assert!(a.agents.is_empty() && a.unknown == Unknown::default());
    }

    #[test]
    fn trailers_footers_and_dates_are_read() {
        let t = trailers("subject\n\nbody: text\n\nCo-Authored-By: Claude <noreply@anthropic.com>\nClaude-Session: https://claude.ai/code/session_x\n");
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].email.as_deref(), Some("noreply@anthropic.com"));
        assert!(trailers("fix: a subject only").is_empty());
        let s =
            commit_signals("x\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)");
        assert!(s.has_generated_footer);
        assert_eq!(parse_iso("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_iso("2026-03-01T00:00:01Z"), Some(1_772_323_201));
        assert_eq!(parse_iso("yesterday"), None);
    }
}
