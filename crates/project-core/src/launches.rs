//! The launch record (managed program spec 5.4): every session started from the app is one `launched` line in the
//! permanent record ([`crate::record`]), and the changes that came out of it are tied to it where that can be told.
//!
//! The session is asked to put `Oratio-Run: <id>` in the description of its pull request. The id is random and says
//! nothing about the project. **The line reports and never grants trust**: an agent can leave it out and anyone can type
//! it. A change without the line that names an approved item is shown as inferred, never as certain.
//!
//! Kept are the time, the tool, SHA-256 hashes of the prompt and the hand-off, the commit and branch the session started
//! from, the ids of its items and the session id given to Claude. The prompt itself is not stored.

use crate::activity::parse_iso;
use crate::git;
use crate::landed::valid_oid;
use crate::pull_view::{plain_text, shown};
use crate::record::{self, Change, Log, Status, PAGE};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

pub(crate) const KIND: &str = "launched";
/// Run lines read from one description.
const MAX_IDS: usize = 5;
const MAX_ITEMS: usize = 200;

/// One press of a launch button.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct Launch {
    /// What the pull request is asked to name.
    pub id: String,
    /// `run` (an approved run), `item`, `worktree` or `project`.
    pub from: String,
    /// `claude`, `codex`, `claude-desktop`, `copilot`, `grok` or `antigravity`; `None` when the prompt was only copied, for any tool.
    pub tool: Option<String>,
    /// `started` (a window was opened with the tool), `notStarted` (no terminal, the command was given to paste),
    /// `copied` (the owner took the prompt to paste) or `failed`.
    pub result: String,
    pub prompt_sha256: Option<String>,
    pub handoff_sha256: Option<String>,
    pub base_commit: Option<String>,
    /// Repository text.
    pub branch: Option<String>,
    /// The session id given to Claude Code. The other tools take none.
    pub session_id: Option<String>,
    /// The approval this belongs to.
    pub run_id: Option<String>,
    /// Row ids, or `#` and the hash of a row without one, as in the rest of the record.
    pub items: Vec<String>,
}

/// 128 random bits as hexadecimal digits. The system seeds [`RandomState`]; the rest only keeps two calls apart.
fn random() -> String {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let mut hash = Sha256::new();
    for _ in 0..4 {
        let mut h = RandomState::new().build_hasher();
        h.write_u64(COUNT.fetch_add(1, Ordering::Relaxed));
        hash.update(h.finish().to_le_bytes());
    }
    hash.update(std::process::id().to_le_bytes());
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    hash.update(now.map_or(0, |d| d.as_nanos()).to_le_bytes());
    hash.finalize()
        .iter()
        .take(16)
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// A new id for the run line.
pub fn new_id() -> String {
    random()[..16].to_string()
}

/// A new session id: a version 4 UUID, the only form Claude Code takes.
pub fn new_session_id() -> String {
    let r = random();
    let variant = ["8", "9", "a", "b"][usize::from(r.as_bytes()[16]) % 4];
    format!(
        "{}-{}-4{}-{variant}{}-{}",
        &r[..8],
        &r[8..12],
        &r[13..16],
        &r[17..20],
        &r[20..32]
    )
}

pub fn sha256(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The line asked for in the pull request.
pub fn run_line(id: &str) -> String {
    format!("Oratio-Run: {id}")
}

/// What is added to a prompt that comes without a hand-off.
pub fn ask(id: &str) -> String {
    format!("If this leads to a pull request, make it from a branch of its own and put this line by itself in its description: {}", run_line(id))
}

fn valid_id(id: &str) -> bool {
    id.len() == 16
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The ids that a description names, each on a line of its own.
pub(crate) fn run_ids(body: &str) -> Vec<String> {
    static LINE: OnceLock<Regex> = OnceLock::new();
    let line = LINE.get_or_init(|| {
        Regex::new(r"(?mi)^[ \t>*`-]*Oratio-Run:[*` \t]*([0-9a-f]{16})[*` \t]*\r?$")
            .expect("fixed pattern")
    });
    let mut out: Vec<String> = Vec::new();
    for c in line.captures_iter(body) {
        let id = c[1].to_ascii_lowercase();
        if !out.contains(&id) {
            out.push(id);
        }
        if out.len() == MAX_IDS {
            break;
        }
    }
    out
}

/// A row id as the record keeps it. Anything else is left out rather than saved.
fn valid_item(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_alphanumeric() || "#-_./:".contains(c))
}

pub(crate) fn valid(data: &Value) -> bool {
    Launch::deserialize(data).is_ok_and(|l| valid_id(&l.id) && !l.result.is_empty())
}

/// Add one launch to the record of the project that `dir`, the folder the session starts in, is a checkout or worktree of.
/// The commit and branch are read there.
pub fn record(data_dir: &Path, dir: &Path, mut launch: Launch, now: i64) -> Result<(), String> {
    launch.base_commit = git::run(dir, &["rev-parse", "--verify", "HEAD"])
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| valid_oid(s));
    launch.branch = git::run(dir, &["symbolic-ref", "--short", "-q", "HEAD"])
        .ok()
        .map(|s| shown(s.trim()))
        .filter(|s| !s.is_empty());
    launch.items.retain(|i| valid_item(i));
    launch.items.truncate(MAX_ITEMS);
    let path = record::file_in(data_dir, dir);
    record::add_line(&path, now, |_| Ok(Some((KIND, json!(launch))))).map(|_| ())
}

/// A landed change that is tied to a session.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Tied {
    pub sha: String,
    /// Repository text.
    pub title: String,
    pub number: Option<u32>,
    pub when: Option<i64>,
    /// Its description names the session. Otherwise it is inferred: it names an item of the session and landed later.
    pub named: bool,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub at: String,
    #[serde(flatten)]
    pub launch: Launch,
    pub changes: Vec<Tied>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub status: Status,
    /// Newest first.
    pub sessions: Vec<Session>,
    pub total: u32,
    pub next: Option<u32>,
    /// Landed changes that name a session this record does not have.
    pub strangers: u32,
}

fn launches(log: &Log) -> Vec<(String, Launch)> {
    let mut seen = HashSet::new();
    log.events
        .iter()
        .filter(|e| e.kind == KIND)
        .filter_map(|e| Some((e.at.clone(), Launch::deserialize(&e.data).ok()?)))
        .filter(|(_, l)| seen.insert(l.id.clone()))
        .map(|(at, mut l)| {
            // the file can be edited by hand, so its text is cleaned again
            l.base_commit = l.base_commit.filter(|c| crate::landed::valid_oid(c));
            l.branch = l.branch.as_deref().map(shown);
            l.items.retain(|i| valid_item(i));
            (at, l)
        })
        .collect()
}

pub(crate) fn count(log: &Log) -> u32 {
    launches(log).len() as u32
}

/// Every session in the order started, with the changes tied to it, and how many changes name an unknown one.
pub(crate) fn sessions(log: &Log) -> (Vec<Session>, u32) {
    let mut out: Vec<Session> = launches(log)
        .into_iter()
        .map(|(at, launch)| Session {
            at,
            launch,
            changes: vec![],
        })
        .collect();
    let by_id: HashMap<String, usize> = out
        .iter()
        .enumerate()
        .map(|(n, s)| (s.launch.id.clone(), n))
        .collect();
    let mut strangers = 0;
    let changes = record::entries(log).0;
    for c in changes.iter().filter(|c| c.facts.part_of.is_none()) {
        if c.facts.runs.is_empty() {
            if let Some(n) = inferred(&out, c) {
                out[n].changes.push(tied(c, false));
            }
            continue;
        }
        let mut known = false;
        for n in c.facts.runs.iter().filter_map(|id| by_id.get(id)) {
            out[*n].changes.push(tied(c, true));
            known = true;
        }
        strangers += u32::from(!known);
    }
    for s in &mut out {
        s.changes
            .sort_by_key(|c| (std::cmp::Reverse(c.named), std::cmp::Reverse(c.when)));
    }
    (out, strangers)
}

fn tied(c: &Change, named: bool) -> Tied {
    Tied {
        sha: c.facts.sha.clone(),
        title: c.facts.title.clone(),
        number: c.facts.how.number,
        when: c.facts.when,
        named,
    }
}

/// The last session before the change landed that was given an item the change names. One that the app opened goes before one
/// whose prompt was only handed over, which may never have been used.
fn inferred(sessions: &[Session], c: &Change) -> Option<usize> {
    let landed = c.facts.when?;
    if c.facts.bot.is_some() {
        return None;
    }
    sessions
        .iter()
        .enumerate()
        .filter(|(_, s)| s.launch.result != "failed")
        .filter(|(_, s)| {
            let items = &s.launch.items;
            c.facts.items.iter().any(|i| items.contains(&i.id))
        })
        .filter_map(|(n, s)| Some((s.launch.result == "started", parse_iso(&s.at)?, n)))
        .filter(|(_, at, _)| *at <= landed)
        .max()
        .map(|(_, _, n)| n)
}

/// The sessions started from the app for one project, newest first, a page at a time. Works offline.
pub fn page(data_dir: &Path, project: &crate::model::Project, offset: u32) -> Page {
    let path = record::record_file(data_dir, project);
    match record::log_of(data_dir, project) {
        Ok(log) => {
            let (mut all, strangers) = sessions(&log);
            all.reverse();
            let total = all.len() as u32;
            let sessions: Vec<Session> = all.into_iter().skip(offset as usize).take(PAGE).collect();
            let end = offset.saturating_add(sessions.len() as u32);
            Page {
                status: record::status_of(&path, &log, None),
                sessions,
                total,
                next: (end < total).then_some(end),
                strangers,
            }
        }
        Err(e) => Page {
            status: record::status_of(
                &path,
                &Log::default(),
                Some(format!("The record could not be read: {e}")),
            ),
            sessions: vec![],
            total: 0,
            next: None,
            strangers: 0,
        },
    }
}

fn result_words(l: &Launch) -> &'static str {
    match l.result.as_str() {
        "started" => "opened",
        "notStarted" => "not opened: the command was given to paste",
        "copied" => "the prompt was copied",
        "failed" => "failed to start",
        _ => "not known",
    }
}

/// `(time, start commit, words)` of the sessions that `takes` accepts by their time, for the audit export.
pub(crate) fn lines(log: &Log, takes: &dyn Fn(i64) -> bool) -> Vec<(String, String, String)> {
    let short = |s: &str| s.chars().take(12).collect::<String>();
    sessions(log)
        .0
        .into_iter()
        .filter(|s| takes(parse_iso(&s.at).unwrap_or(0)))
        .map(|s| {
            let l = &s.launch;
            let mut parts = vec![format!(
                "session {}: {}, {}",
                l.id,
                l.tool.as_deref().unwrap_or("no tool chosen"),
                result_words(l)
            )];
            let mut add = |what: &str, v: Option<&str>| {
                parts.extend(v.map(|v| format!("{what} {v}")));
            };
            add("run", l.run_id.as_deref());
            add("branch", l.branch.as_deref());
            add("Claude session id", l.session_id.as_deref());
            add("prompt SHA-256", l.prompt_sha256.as_deref());
            add("hand-off SHA-256", l.handoff_sha256.as_deref());
            if !l.items.is_empty() {
                parts.push(format!("items {}", l.items.join(" ")));
            }
            for (named, words) in [
                (true, "changes that name it"),
                (false, "changes inferred from an item"),
            ] {
                let of: Vec<String> = s
                    .changes
                    .iter()
                    .filter(|c| c.named == named)
                    .map(|c| short(&c.sha))
                    .collect();
                if !of.is_empty() {
                    parts.push(format!("{words}: {}", of.join(" ")));
                }
            }
            let commit = l.base_commit.clone().unwrap_or_default();
            (s.at, commit, plain_text(&parts.join("; ")))
        })
        .collect()
}

#[cfg(test)]
#[path = "launches_tests.rs"]
mod tests;
