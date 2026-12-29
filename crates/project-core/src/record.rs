//! The permanent record (managed program spec 5.1): one append-only JSON Lines file per project in `<app data>/record/`,
//! holding what the Landed view saw, later corrections, run approvals, sessions started from the app
//! ([`crate::launches`]), spot checks ([`crate::spot`]), the owner's answers about the project ([`crate::survey`]), approvals of screens
//! ([`crate::design_review`]), what the owner said after trying a check ([`crate::try_it`]), the values
//! the owner measured for goals ([`crate::goal_results`]), the Operate checklist and its marks ([`crate::operate`]), the
//! lessons of finished milestones ([`crate::look_back`]) and how far back the reads reached.
//!
//! Writes go to the app's own data folder only, never into a repository. The record file is opened in append mode and
//! **no code path rewrites, truncates or deletes it**. A lock file beside it keeps two windows from interleaving or
//! writing the same fact twice. A damaged line is left where it is, counted and reported.
//!
//! It holds titles, numbers, commit ids, states, item ids, agent names, the owner's spot check notes, survey answers, goal values, Operate notes and lessons. No bodies, diffs, file names or contents,
//! and the app adds no money or account names: what the owner types is kept as typed. It is one computer's copy and is not tamper-proof.
//!
//! **Unknown never replaces known.** A fact that was unknown and is now known is a `changed` line. A fact that was known
//! and cannot be read now (offline, rate limited, lookups off) is not recorded as a change.

use crate::activity::parse_iso;
use crate::design_review;
use crate::edit_items;
use crate::git;
use crate::goal_results;
use crate::guardrails;
use crate::handoff::{iso_utc, ApprovedItem, RunRecord};
use crate::landed::{slug_of, Files, Landed, Row, NO_DEFAULT};
use crate::launches;
use crate::look_back;
use crate::model::Project;
use crate::operate;
use crate::parse::row_id;
use crate::project_draft;
use crate::pull_view::shown;
use crate::spot;
use crate::survey;
use crate::try_it;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The schema version written on every line.
pub const VERSION: u32 = 1;
/// The most of one record file that is read. A larger record is reported and nothing more is added to it.
pub const MAX_BYTES: u64 = 64 * 1024 * 1024;
const MAX_LINE: usize = 256 * 1024;
const LOCK_WAIT: Duration = Duration::from_secs(10);
/// Entries in one page of the saved record.
pub const PAGE: usize = 50;
/// Damaged line numbers listed; all are counted.
const MAX_LISTED: usize = 20;
const HISTORY_NOTES: [&str; 3] = [
    "The history could not be read",
    "The history was too large to read further",
    "This is a shallow clone; older history is not in it",
];

/// One writer at a time in this process; the lock file does the same between processes.
static WRITER: Mutex<()> = Mutex::new(());

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct HowFact {
    pub kind: String,
    pub number: Option<u32>,
    /// The other branch, for `otherBranch`.
    pub base: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Sign {
    pub agent: String,
    pub role: String,
    pub confidence: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ItemRef {
    /// The row id (`Q54`), or `#` and the hash of the row's text when it has none.
    pub id: String,
    pub by: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FilesFact {
    /// `checked` or `partial`.
    pub state: String,
    /// Kind of flag and how many files have it. No file names.
    pub flags: BTreeMap<String, u32>,
}

/// What the record holds about one landed change.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct Facts {
    pub sha: String,
    /// Other commits of the same change.
    pub also: Vec<String>,
    pub title: String,
    pub when: Option<i64>,
    pub commits: u32,
    pub how: HowFact,
    pub agents: Vec<Sign>,
    /// The models that its commits name. Empty when they name none, and in lines written before this was kept.
    pub models: Vec<String>,
    /// The sessions of the app that its description names. Empty when it names none, and in lines written before this was
    /// kept.
    pub runs: Vec<String>,
    pub bot: Option<String>,
    pub merged_by: String,
    pub checks: String,
    pub failed_after_merge: Option<bool>,
    pub cancelled_after_merge: Option<bool>,
    /// The merged commit's checks when their result is still open: `pending` or `unknown`. `None` once they finished,
    /// when there are none, and in lines written before this was kept.
    pub after_open: Option<String>,
    pub review_people: String,
    pub review_bots: String,
    pub items: Vec<ItemRef>,
    /// `None` while the changed files were not checked.
    pub files: Option<FilesFact>,
    /// This commit was later seen as part of the change with this commit id.
    pub part_of: Option<String>,
}

/// One line of the file.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Event {
    pub v: u32,
    pub seq: u64,
    pub at: String,
    pub kind: String,
    pub data: Value,
}

/// A record file as read.
#[derive(Debug, Default)]
pub struct Log {
    pub events: Vec<Event>,
    /// Line numbers that could not be read, from 1.
    pub damaged: Vec<u32>,
    /// Lines of a kind or version this app does not know. They are kept.
    pub unknown: u32,
    /// The file is larger than the app reads.
    pub truncated: bool,
    torn: bool,
    last_seq: u64,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// Where the record is kept.
    pub file: String,
    /// Landed changes saved.
    pub changes: u32,
    pub approvals: u32,
    /// Sessions started from the app.
    pub launches: u32,
    /// When the first line was written.
    pub since: Option<String>,
    pub damaged: u32,
    /// The first damaged line numbers.
    pub damaged_lines: Vec<u32>,
    pub unknown_kinds: u32,
    pub truncated: bool,
    /// Why something was not saved or read. Shown as a warning.
    pub warning: Option<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Correction {
    pub at: String,
    /// Field name to `{ "old": ..., "new": ... }`.
    pub changes: BTreeMap<String, Value>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub recorded_at: String,
    /// The facts now, with every correction applied.
    #[serde(flatten)]
    pub facts: Facts,
    pub attention: Vec<&'static str>,
    pub corrections: Vec<Correction>,
    /// Spot check verdicts, oldest first; the last one stands.
    pub verdicts: Vec<spot::Said>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ApprovedRef {
    pub id: String,
    pub hash: String,
}

/// Limits asked of a run, without money.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct LimitsFact {
    pub per_item_minutes: Option<u32>,
    pub run_minutes: Option<u32>,
    pub per_item_tokens: Option<u64>,
    pub run_tokens: Option<u64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Approval {
    pub run_id: String,
    pub approved_at: String,
    pub items: Vec<ApprovedRef>,
    /// Items held back from the run.
    pub held: u32,
    pub limits: LimitsFact,
    /// Copied from a run record written before this record existed, or that could not be saved at the time.
    pub imported: bool,
}

#[derive(Serialize, Clone, Debug)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Entry {
    Change(Box<Change>),
    Approval(Approval),
}

impl Entry {
    fn time(&self) -> i64 {
        match self {
            Entry::Change(c) => c.time(),
            Entry::Approval(a) => parse_iso(&a.approved_at).unwrap_or(0),
        }
    }
}

impl Change {
    /// When it landed, or when it was first recorded if that is not known.
    pub(crate) fn time(&self) -> i64 {
        self.facts
            .when
            .or_else(|| parse_iso(&self.recorded_at))
            .unwrap_or(0)
    }
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub status: Status,
    /// Newest first.
    pub entries: Vec<Entry>,
    pub total: u32,
    /// Pass as `offset` for the next, older page.
    pub next: Option<u32>,
}

pub(crate) fn plain(path: &Path) -> String {
    let s = path.to_string_lossy();
    s.strip_prefix(r"\\?\").unwrap_or(&s).to_string()
}

fn common_dir(dir: &Path) -> Option<PathBuf> {
    let out = git::run(dir, &["rev-parse", "--git-common-dir"]).ok()?;
    fs::canonicalize(dir.join(out.trim())).ok()
}

/// Whether `dir` is a folder within a larger repository, not the root of a checkout or a bare repository. What git
/// lists there is the larger repository's history.
fn nested(dir: &Path, common: &Path) -> bool {
    !dir.join(".git").exists() && fs::canonicalize(dir).map_or(true, |d| d != common)
}

pub(crate) fn inside_another_repo(project: &Project) -> bool {
    let dir = Path::new(&project.path);
    !project.remote_only && common_dir(dir).is_some_and(|c| nested(dir, &c))
}

/// The same folder for every worktree of a repository: the main checkout, or the bare repository itself. A folder within
/// a larger repository is its own.
pub(crate) fn main_root(dir: &Path) -> String {
    let here = || plain(&fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf()));
    let Some(common) = common_dir(dir).filter(|c| !nested(dir, c)) else {
        return here();
    };
    match (common.file_name(), common.parent()) {
        (Some(name), Some(parent)) if name == ".git" => plain(parent),
        _ => plain(&common),
    }
}

/// What names a project's record: its main repository root, or the address of one read remotely.
fn key_of(project: &Project) -> String {
    if project.remote_only {
        project.path.to_ascii_lowercase()
    } else {
        main_root(Path::new(&project.path))
    }
}

fn slug(key: &str) -> String {
    let last = key
        .rsplit(['/', '\\', ':'])
        .find(|p| !p.is_empty())
        .unwrap_or_default();
    crate::export::slug(last).chars().take(40).collect()
}

pub(crate) fn record_name(key: &str) -> String {
    let hash: String = Sha256::digest(key.as_bytes())
        .iter()
        .take(8)
        .map(|b| format!("{b:02x}"))
        .collect();
    format!("{}-{hash}.jsonl", slug(key))
}

pub fn record_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("record")
}

/// Where the record of `project` is kept, whether or not it exists yet.
pub fn record_file(data_dir: &Path, project: &Project) -> PathBuf {
    record_dir(data_dir).join(record_name(&key_of(project)))
}

pub(crate) fn refuse_link(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_symlink() => Err(format!(
            "{} is a symlink: it was left as it is",
            path.display()
        )),
        _ => Ok(()),
    }
}

/// Open a file of the record without following a link, readable by the owner alone on Unix.
pub(crate) fn open(path: &Path, options: &mut OpenOptions) -> Result<File, String> {
    refuse_link(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_FLAG_OPEN_REPARSE_POINT: a link put there after the check is opened as itself, not followed
        options.custom_flags(0x0020_0000);
    }
    let fail = |e: std::io::Error| format!("{}: {e}", path.display());
    let file = options.open(path).map_err(fail)?;
    let meta = file.metadata().map_err(fail)?;
    if !meta.is_file() {
        return Err(format!("{} is not an ordinary file", path.display()));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o077 != 0 {
            file.set_permissions(fs::Permissions::from_mode(0o600))
                .map_err(fail)?;
        }
    }
    Ok(file)
}

pub(crate) fn make_dir(dir: &Path) -> Result<(), String> {
    refuse_link(dir)?;
    let mut b = fs::DirBuilder::new();
    b.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        b.mode(0o700);
    }
    b.create(dir).map_err(|e| format!("{}: {e}", dir.display()))
}

/// Hold the record of one project while `work` runs, so that reading what is there and adding to it is one step.
pub(crate) fn locked<T>(
    path: &Path,
    work: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let dir = path.parent().ok_or("the record has no folder")?;
    make_dir(dir)?;
    let _one = WRITER.lock().unwrap_or_else(|e| e.into_inner());
    let lock = open(
        &path.with_extension("lock"),
        OpenOptions::new().read(true).append(true).create(true),
    )?;
    let started = Instant::now();
    loop {
        match lock.try_lock() {
            Ok(()) => break,
            Err(fs::TryLockError::WouldBlock) if started.elapsed() < LOCK_WAIT => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(fs::TryLockError::WouldBlock) => {
                return Err("another window is still writing the record".into())
            }
            Err(fs::TryLockError::Error(e)) => {
                return Err(format!("the record could not be locked: {e}"))
            }
        }
    }
    let out = work();
    let _ = lock.unlock();
    out
}

fn known_kind(kind: &str) -> bool {
    matches!(
        kind,
        "landed"
            | "changed"
            | "approved"
            | "read"
            | "spotChecks"
            | "verdict"
            | guardrails::KIND
            | launches::KIND
            | survey::KIND
            | project_draft::KIND
            | edit_items::KIND
            | design_review::KIND
            | try_it::KIND
            | goal_results::KIND
            | operate::KIND
            | look_back::KIND
    )
}

fn valid_data(kind: &str, data: &Value) -> bool {
    match kind {
        "landed" => Facts::deserialize(data).is_ok_and(|f| !f.sha.is_empty()),
        "changed" => data["sha"].is_string() && data["changes"].is_object(),
        "approved" => Approval::deserialize(data).is_ok(),
        "spotChecks" => spot::valid_setting(data),
        "verdict" => spot::valid_verdict(data),
        guardrails::KIND => guardrails::valid(data),
        launches::KIND => launches::valid(data),
        survey::KIND => survey::valid(data),
        project_draft::KIND => project_draft::valid(data),
        edit_items::KIND => edit_items::valid(data),
        design_review::KIND => design_review::valid(data),
        try_it::KIND => try_it::valid(data),
        goal_results::KIND => goal_results::valid(data),
        operate::KIND => operate::valid(data),
        look_back::KIND => look_back::valid(data),
        _ => data.is_object(),
    }
}

/// Read a record. A missing file is an empty record.
fn load(path: &Path, max: u64) -> Result<Log, String> {
    refuse_link(path)?;
    let mut log = Log::default();
    if !path.exists() {
        return Ok(log);
    }
    let mut bytes = Vec::new();
    open(path, OpenOptions::new().read(true))?
        .take(max + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    log.truncated = bytes.len() as u64 > max;
    if log.truncated {
        bytes.truncate(max as usize);
    }
    log.torn = bytes.last().is_some_and(|b| *b != b'\n');
    let mut lines: Vec<&[u8]> = bytes.split(|b| *b == b'\n').collect();
    // after the last newline there is nothing, or (cut at the limit) only part of a line
    if lines.last().is_some_and(|l| l.is_empty()) || log.truncated {
        lines.pop();
    }
    for (n, line) in lines.iter().enumerate() {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let event = (line.len() <= MAX_LINE)
            .then(|| serde_json::from_slice::<Event>(line).ok())
            .flatten();
        let number = n as u32 + 1;
        match event {
            Some(e) => {
                log.last_seq = log.last_seq.max(e.seq);
                if e.v != VERSION || !known_kind(&e.kind) {
                    log.unknown += 1;
                } else if !valid_data(&e.kind, &e.data) {
                    log.damaged.push(number);
                } else {
                    log.events.push(e);
                }
            }
            None => log.damaged.push(number),
        }
    }
    Ok(log)
}

/// The lines of one kind, without reading the others: a scan asks this of every project.
pub(crate) fn events_of(
    data_dir: &Path,
    project: &Project,
    kind: &str,
) -> Result<Vec<Event>, String> {
    if !record_dir(data_dir).is_dir() {
        return Ok(vec![]);
    }
    let path = record_file(data_dir, project);
    refuse_link(&path)?;
    if !path.exists() {
        return Ok(vec![]);
    }
    let mut bytes = Vec::new();
    open(&path, OpenOptions::new().read(true))?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("the saved record is larger than the app reads".into());
    }
    // as `append` writes it; inside a text the quotes would be escaped
    let mark = format!("\"kind\":\"{kind}\"");
    Ok(bytes
        .split(|b| *b == b'\n')
        .filter(|l| l.len() <= MAX_LINE)
        .filter_map(|l| std::str::from_utf8(l).ok().filter(|l| l.contains(&mark)))
        .filter_map(|l| serde_json::from_str::<Event>(l).ok())
        .filter(|e| e.v == VERSION && e.kind == kind && valid_data(kind, &e.data))
        .collect())
}

/// Add one line per fact at the end of the file. Nothing already there is touched.
fn append(path: &Path, log: &Log, lines: &[(&str, Value)], at: i64) -> Result<(), String> {
    if lines.is_empty() {
        return Ok(());
    }
    if log.truncated {
        return Err(
            "the record is larger than the app reads, so nothing more is added; move the file aside to start a new one"
                .into(),
        );
    }
    let fail = |e: std::io::Error| format!("{}: {e}", path.display());
    let mut file = open(path, OpenOptions::new().append(true).create(true))?;
    // a torn last line keeps its own line
    if log.torn {
        file.write_all(b"\n").map_err(fail)?;
    }
    for (n, (kind, data)) in lines.iter().enumerate() {
        let event = Event {
            v: VERSION,
            seq: log.last_seq + 1 + n as u64,
            at: iso_utc(at),
            kind: (*kind).to_string(),
            data: data.clone(),
        };
        let mut line = serde_json::to_vec(&event).map_err(|e| e.to_string())?;
        line.push(b'\n');
        file.write_all(&line).map_err(fail)?;
    }
    file.flush().map_err(fail)?;
    file.sync_data().map_err(fail)
}

fn word(v: impl Serialize) -> String {
    serde_json::to_value(v)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

fn files_fact(files: &Files) -> Option<FilesFact> {
    if files.state == "notChecked" {
        return None;
    }
    let mut flags = BTreeMap::new();
    for f in &files.flags {
        *flags.entry(f.kind.to_string()).or_insert(0) += 1;
    }
    Some(FilesFact {
        state: files.state.to_string(),
        flags,
    })
}

/// A row of the Landed view as the record keeps it.
fn facts_of(row: &Row) -> Facts {
    // nothing is told while the merged commit's checks are running or there are none
    let after = row.how.kind == "pull"
        && row.after_known
        && !matches!(row.merged_checks, "pending" | "none");
    Facts {
        sha: row.sha.clone(),
        also: row
            .shas
            .iter()
            .filter(|s| **s != row.sha)
            .cloned()
            .collect(),
        title: row.title.clone(),
        when: row.when,
        commits: row.commits,
        how: HowFact {
            kind: row.how.kind.to_string(),
            number: row.how.number,
            base: row.how.base.clone(),
        },
        // the matches behind a sign can name accounts, so they are left out
        agents: row
            .agents
            .iter()
            .map(|a| Sign {
                agent: word(a.agent),
                role: word(a.role),
                confidence: word(a.confidence),
            })
            .collect(),
        models: row.models.clone(),
        runs: row.runs.clone(),
        bot: row.bot.map(str::to_string),
        merged_by: row.merged_by.to_string(),
        checks: row.checks.to_string(),
        failed_after_merge: after.then_some(row.failed_after_merge),
        cancelled_after_merge: after.then_some(row.cancelled_after_merge),
        // a change whose own checks failed is flagged already
        after_open: (row.how.kind == "pull"
            && row.checks != "failed"
            && matches!(row.merged_checks, "pending" | "unknown"))
        .then(|| row.merged_checks.to_string()),
        review_people: row.review.people.to_string(),
        review_bots: row.review.bots.to_string(),
        items: row
            .items
            .iter()
            .map(|i| ItemRef {
                id: i.row_id.clone().unwrap_or_else(|| format!("#{}", i.hash)),
                by: i.by.to_string(),
            })
            .collect(),
        files: files_fact(&row.files),
        part_of: None,
    }
}

/// Changed files as now known, unless that knows less than what is recorded.
fn better_files(old: &Option<FilesFact>, new: Option<FilesFact>) -> Option<FilesFact> {
    match new {
        Some(f) if f.state == "checked" || old.as_ref().is_none_or(|o| o.state != "checked") => {
            Some(f)
        }
        _ => old.clone(),
    }
}

/// The recorded facts with what is known now. `unconfirmed` means a failed check whose conclusions could not be read,
/// which may be the cancelled one already recorded. `whole` is false when GitHub answered only in part.
fn corrected(old: &Facts, new: &Facts, unconfirmed: bool, whole: bool) -> Facts {
    let mut next = old.clone();
    // only added, and git alone knows them as well as GitHub does
    for m in &new.models {
        if !next.models.contains(m) {
            next.models.push(m.clone());
        }
    }
    // Grok Build signs with Cursor's address, which older versions of this app saved as Cursor. That sign is replaced,
    // unless this read holds it too, or saw less than the one before: part of an answer, another way of landing, or fewer
    // commits.
    let wrong = |a: &Sign| a.agent == "cursor" && a.role == "authored" && a.confidence == "high";
    if whole
        && new.agents.iter().any(|a| a.agent == "grok")
        && !new.agents.iter().any(wrong)
        && new.commits >= old.commits
        && (new.how.kind == old.how.kind || old.how.kind == "unknown")
        && old.agents.iter().any(wrong)
    {
        next.agents.retain(|a| !wrong(a));
        for a in &new.agents {
            if matches!(a.agent.as_str(), "grok" | "cursor") && !next.agents.contains(a) {
                next.agents.push(a.clone());
            }
        }
    }
    // nothing is known of how it landed: what git alone says never replaces anything
    if new.how.kind == "unknown" {
        return next;
    }
    let first_look = old.how.kind == "unknown";
    let say = |to: &mut String, from: &String| {
        if !from.is_empty() && from != "unknown" {
            to.clone_from(from);
        }
    };
    // a failure or a cancellation stands until something finished says otherwise: a re-run still in progress, or a rollup
    // that is gone, shows nothing
    let open_again = matches!(new.checks.as_str(), "pending" | "none")
        && matches!(old.checks.as_str(), "failed" | "cancelled");
    next.how = new.how.clone();
    if !new.title.is_empty() {
        next.title.clone_from(&new.title);
    }
    next.when = new.when.or(old.when);
    if first_look || new.commits > old.commits {
        next.commits = new.commits;
    }
    // signs, linked items and commits are only added: a partial read or another branch's tracker can list fewer
    for a in &new.agents {
        if !next.agents.contains(a) {
            next.agents.push(a.clone());
        }
    }
    for i in &new.items {
        if !next.items.iter().any(|x| x.id == i.id) {
            next.items.push(i.clone());
        }
    }
    for r in &new.runs {
        if !next.runs.contains(r) {
            next.runs.push(r.clone());
        }
    }
    for s in &new.also {
        if !next.also.contains(s) {
            next.also.push(s.clone());
        }
    }
    next.bot = new.bot.clone().or_else(|| old.bot.clone());
    say(&mut next.merged_by, &new.merged_by);
    if !(open_again || unconfirmed && old.checks == "cancelled" && new.checks == "failed") {
        say(&mut next.checks, &new.checks);
    }
    say(&mut next.review_people, &new.review_people);
    say(&mut next.review_bots, &new.review_bots);
    if !(unconfirmed && old.cancelled_after_merge == Some(true)) {
        next.failed_after_merge = new.failed_after_merge.or(old.failed_after_merge);
        next.cancelled_after_merge = new.cancelled_after_merge.or(old.cancelled_after_merge);
    }
    let finished = old.failed_after_merge.is_some();
    match new.after_open.as_deref() {
        None => next.after_open = None,
        // a run started again does not take back a result, and "not read" replaces nothing
        Some("pending") if !finished => next.after_open.clone_from(&new.after_open),
        Some(_) if first_look => next.after_open.clone_from(&new.after_open),
        Some(_) => {}
    }
    next.files = better_files(&old.files, new.files.clone());
    next
}

/// `{ field: { old, new } }` for every field that differs.
fn differences(old: &Facts, new: &Facts) -> Map<String, Value> {
    let object = |f: &Facts| match serde_json::to_value(f) {
        Ok(Value::Object(m)) => m,
        _ => Map::new(),
    };
    let (a, b) = (object(old), object(new));
    b.into_iter()
        .filter(|(k, v)| a.get(k) != Some(v))
        .map(|(k, v)| {
            let was = a.get(&k).cloned().unwrap_or(Value::Null);
            (k, json!({ "old": was, "new": v }))
        })
        .collect()
}

fn changed(sha: &str, changes: Map<String, Value>) -> (&'static str, Value) {
    ("changed", json!({ "sha": sha, "changes": changes }))
}

/// Every change in the order first recorded, with its corrections applied, and every approval.
pub fn entries(log: &Log) -> (Vec<Change>, Vec<Approval>) {
    let mut order: Vec<String> = Vec::new();
    let mut held: HashMap<String, (String, Value, Vec<Correction>)> = HashMap::new();
    let mut approvals = Vec::new();
    let mut said: HashMap<String, Vec<spot::Said>> = HashMap::new();
    for e in &log.events {
        match e.kind.as_str() {
            "landed" => {
                let sha = e.data["sha"].as_str().unwrap_or_default().to_string();
                held.entry(sha.clone()).or_insert_with(|| {
                    order.push(sha);
                    (e.at.clone(), e.data.clone(), vec![])
                });
            }
            "changed" => {
                let sha = e.data["sha"].as_str().unwrap_or_default();
                let (Some((_, now, list)), Some(changes)) =
                    (held.get_mut(sha), e.data["changes"].as_object())
                else {
                    continue;
                };
                for (field, c) in changes {
                    now[field.as_str()] = c["new"].clone();
                }
                list.push(Correction {
                    at: e.at.clone(),
                    changes: changes.clone().into_iter().collect(),
                });
            }
            "verdict" => {
                if let Ok(mut verdict) = spot::Verdict::deserialize(&e.data) {
                    verdict.note = spot::clean_note(&verdict.note);
                    let at = e.at.clone();
                    let list = said.entry(verdict.sha.clone()).or_default();
                    list.push(spot::Said { at, verdict });
                }
            }
            "approved" => approvals.extend(Approval::deserialize(&e.data).ok()),
            _ => {}
        }
    }
    let changes = order
        .iter()
        .filter_map(|sha| {
            let (recorded_at, now, corrections) = held.remove(sha)?;
            let mut facts = Facts::deserialize(&now).ok()?;
            // the file can be edited by hand, so its text is cleaned again
            facts.title = shown(&facts.title);
            facts.runs.iter_mut().for_each(|r| *r = shown(r));
            facts.how.base = facts.how.base.as_deref().map(shown);
            let attention = attention(&facts);
            Some(Change {
                recorded_at,
                facts,
                attention,
                corrections,
                verdicts: said.remove(sha).unwrap_or_default(),
            })
        })
        .collect();
    (changes, approvals)
}

/// The same rules as the Landed view.
fn attention(f: &Facts) -> Vec<&'static str> {
    let mut a = Vec::new();
    if matches!(f.how.kind.as_str(), "direct" | "otherBranch") {
        a.push("straight");
    }
    match f.checks.as_str() {
        "failed" => a.push("checksFailed"),
        "cancelled" => a.push("checksCancelled"),
        "none" => a.push("noChecks"),
        _ => {}
    }
    if f.failed_after_merge == Some(true) {
        a.push("failedAfterMerge");
    }
    if f.files.as_ref().is_some_and(|x| !x.flags.is_empty()) {
        a.push("riskyFiles");
    }
    a
}

/// The record of one project as it is now; an empty one when there is none.
pub(crate) fn log_of(data_dir: &Path, project: &Project) -> Result<Log, String> {
    load(&record_file(data_dir, project), MAX_BYTES)
}

pub(crate) fn status_of(path: &Path, log: &Log, warning: Option<String>) -> Status {
    let (changes, approvals) = entries(log);
    let warning = warning.or_else(|| {
        log.truncated.then(|| {
            "The record is larger than the app reads: only its beginning is shown and nothing more is added".to_string()
        })
    });
    Status {
        file: plain(path),
        changes: changes.iter().filter(|c| c.facts.part_of.is_none()).count() as u32,
        approvals: approvals.len() as u32,
        launches: launches::count(log),
        since: log.events.first().map(|e| e.at.clone()),
        damaged: log.damaged.len() as u32,
        damaged_lines: log.damaged.iter().copied().take(MAX_LISTED).collect(),
        unknown_kinds: log.unknown,
        truncated: log.truncated,
        warning,
    }
}

/// A span of time that reads have covered. `from` is `i64::MIN` when history was read to its beginning.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub from: i64,
    pub to: i64,
}

fn read_span(data: &Value, at: i64, earlier: &[Value]) -> Option<Span> {
    let oldest = data["oldestAt"].as_i64()?;
    let newest = data["newestAt"].as_i64()?;
    let to = match data["from"].as_str() {
        // the newest page from GitHub says there is nothing newer at the time it was read
        // the clock is not believed beyond what GitHub said the time could be
        None if data["github"] == "ok" => data["answeredBy"].as_i64().map_or(at, |b| at.min(b)),
        None => newest,
        // an older page reaches up to the page that pointed at it
        Some(f) => earlier
            .iter()
            .rev()
            .find(|r| r["next"] == f)
            .and_then(|r| r["oldestAt"].as_i64())
            .unwrap_or(newest),
    };
    let to = to.max(newest);
    Some(Span {
        from: if data["complete"] == true {
            i64::MIN
        } else {
            oldest.min(to)
        },
        to,
    })
}

/// What the reads covered, merged. With `ok_only`, only reads GitHub answered.
///
/// A read stamped later than `now`, or than a line written after it, was made while the clock was ahead: its own time is
/// not believed, and it reaches only its newest commit. Otherwise it would hide for good what was never read.
pub fn coverage(log: &Log, ok_only: bool, now: i64) -> Vec<Span> {
    coverage_of(log, &|read| !ok_only || read["github"] == "ok", now)
}

/// GitHub answered this read, if only in part.
fn answered(read: &Value) -> bool {
    read["github"] == "ok" || read["github"] == "partial"
}

/// Where to read on to join the newest pages to what was read before them: a page of history that was begun and not
/// followed to its end leaves a gap. `None` when there is none, or when `most` pages did not reach it.
pub(crate) fn unfinished(log: &Log, most: usize, now: i64) -> Option<String> {
    let spans = coverage_of(log, &answered, now);
    let [.., before, last] = spans.as_slice() else {
        return None;
    };
    let pages: Vec<&Value> = log
        .events
        .iter()
        .map(|e| &e.data)
        .zip(&log.events)
        .filter(|(d, e)| e.kind == "read" && answered(d))
        .filter(|(d, _)| {
            let at = d["oldestAt"].as_i64();
            at.is_some_and(|at| at > before.to && at <= last.to)
        })
        .map(|(d, _)| d)
        .collect();
    if pages.iter().filter(|d| d["from"].is_string()).count() + 1 >= most {
        return None;
    }
    let lowest = pages.iter().rev().min_by_key(|d| d["oldestAt"].as_i64())?;
    lowest["next"].as_str().map(String::from)
}

fn coverage_of(log: &Log, takes: &dyn Fn(&Value) -> bool, now: i64) -> Vec<Span> {
    // small corrections of the clock are not a clock that was wrong
    const SLACK: i64 = 300;
    let mut limit = now;
    let mut times: Vec<i64> = log
        .events
        .iter()
        .rev()
        .map(|e| {
            let at = parse_iso(&e.at).unwrap_or(0);
            if at > limit.saturating_add(SLACK) {
                return 0;
            }
            if at > 0 {
                limit = limit.min(at);
            }
            at
        })
        .collect();
    times.reverse();
    let mut earlier: Vec<Value> = Vec::new();
    let mut spans = Vec::new();
    for (e, at) in log.events.iter().zip(times) {
        if e.kind != "read" {
            continue;
        }
        if takes(&e.data) {
            spans.extend(read_span(&e.data, at, &earlier));
        }
        earlier.push(e.data.clone());
    }
    spans.sort_by_key(|s| (s.from, s.to));
    let mut merged: Vec<Span> = Vec::new();
    for s in spans {
        match merged.last_mut() {
            Some(last) if s.from <= last.to => last.to = last.to.max(s.to),
            _ => merged.push(s),
        }
    }
    merged
}

/// How far down the branch a page reached, as a time: everything that landed since then is on it. A commit's own date
/// can be far older than the day it landed, so the smallest date is not used. A pull request's merge time is when it
/// landed, so the lowest one in the lower half of the page is taken; without one, the middle date of the page, which
/// claims less than was read rather than more.
fn reach(rows: &[Row]) -> Option<i64> {
    let lower = &rows[rows.len() / 2..];
    let merged = lower.iter().rev().find(|r| r.how.kind == "pull");
    merged.and_then(|r| r.when).or_else(|| {
        let mut times: Vec<i64> = rows.iter().filter_map(|r| r.when).collect();
        times.sort_unstable();
        times.get(times.len() / 2).copied()
    })
}

/// The line to add about how far this read reached, when it reached somewhere new: an older commit, a newer one, a
/// later day, or the same span with GitHub's answers for the first time.
fn read_line(
    log: &Log,
    landed: &Landed,
    from: Option<&str>,
    repo: Option<&str>,
    now: i64,
) -> Option<Value> {
    let timed: Vec<(&str, i64)> = landed
        .rows
        .iter()
        .filter_map(|r| Some((r.sha.as_str(), r.when?)))
        .collect();
    let newest = timed.iter().max_by_key(|(_, t)| *t)?;
    let oldest_at = reach(&landed.rows)?;
    let oldest = landed.rows.last().map(|r| r.sha.as_str());
    let complete =
        landed.older.is_none() && !landed.notes.iter().any(|n| HISTORY_NOTES.contains(n));
    let data = json!({
        "from": from, "next": landed.older, "newest": newest.0, "newestAt": newest.1, "oldest": oldest,
        "oldestAt": oldest_at, "github": landed.github, "branch": landed.default_branch, "complete": complete,
        "repo": repo, "answeredBy": landed.answered_by,
    });
    let reads: Vec<Value> = log
        .events
        .iter()
        .filter(|e| e.kind == "read")
        .map(|e| e.data.clone())
        .collect();
    let span = read_span(&data, now, &reads)?;
    let ok = landed.github == "ok";
    let day = |t: i64| t.div_euclid(86_400);
    // the newest page adds a line a day at most; an older one closes a gap, which can be within a day
    let reaches = |s: &Span| match from {
        None => day(s.to) >= day(span.to),
        Some(_) => s.to >= span.to,
    };
    let covered = coverage(log, ok, now)
        .iter()
        .any(|s| s.from <= span.from && reaches(s));
    let new_head = from.is_none()
        && !reads
            .iter()
            .any(|r| r["newest"] == newest.0 && (!ok || r["github"] == "ok"));
    (!covered || new_head).then_some(data)
}

/// The approved rows as the record names them.
pub fn item_ids(run: &RunRecord) -> Vec<String> {
    let id = |i: &ApprovedItem| row_id(i.title()).unwrap_or_else(|| format!("#{}", i.hash));
    run.items.iter().map(id).collect()
}

fn approval_of(run: &RunRecord, imported: bool) -> Approval {
    Approval {
        run_id: run.id.clone(),
        approved_at: run.created.clone(),
        items: item_ids(run)
            .into_iter()
            .zip(&run.items)
            .map(|(id, i)| ApprovedRef {
                id,
                hash: i.hash.clone(),
            })
            .collect(),
        held: run.on_hold.len() as u32,
        limits: LimitsFact {
            per_item_minutes: run.limits.per_item_minutes,
            run_minutes: run.limits.run_minutes,
            per_item_tokens: run.limits.per_item_tokens,
            run_tokens: run.limits.run_tokens,
        },
        imported,
    }
}

fn same_run(a: &Approval, b: &Approval) -> bool {
    a.run_id == b.run_id && a.approved_at == b.approved_at && a.items == b.items
}

/// Run records in `<data>/runs` of this project that the record does not have yet.
fn unrecorded_runs(data_dir: &Path, key: &str, log: &Log) -> Vec<(&'static str, Value)> {
    let Ok(dir) = fs::read_dir(data_dir.join("runs")) else {
        return vec![];
    };
    let have = entries(log).1;
    let mut roots: HashMap<String, Option<String>> = HashMap::new();
    let mut out: Vec<Approval> = dir
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter(|e| {
            e.metadata()
                .is_ok_and(|m| m.is_file() && m.len() < MAX_LINE as u64)
        })
        .filter_map(|e| fs::read_to_string(e.path()).ok())
        .filter_map(|text| serde_json::from_str::<RunRecord>(&text).ok())
        .filter(|r| {
            let root = roots.entry(r.project.clone()).or_insert_with(|| {
                let dir = Path::new(&r.project);
                dir.is_dir().then(|| main_root(dir))
            });
            root.as_deref() == Some(key)
        })
        .map(|r| approval_of(&r, true))
        .filter(|a| !have.iter().any(|h| same_run(h, a)))
        .collect();
    out.sort_by(|a, b| (&a.approved_at, &a.run_id).cmp(&(&b.approved_at, &b.run_id)));
    out.iter().map(|a| ("approved", json!(a))).collect()
}

/// The record of one project, read after copying in any run record it does not have. The last value says why that copy
/// failed.
pub(crate) fn open_record(
    data_dir: &Path,
    project: &Project,
    now: i64,
) -> Result<(PathBuf, Log, Option<String>), String> {
    let key = key_of(project);
    let path = record_dir(data_dir).join(record_name(&key));
    locked(&path, || {
        let mut log = load(&path, MAX_BYTES)?;
        let mut warning = None;
        let runs = unrecorded_runs(data_dir, &key, &log);
        if !runs.is_empty() {
            match append(&path, &log, &runs, now) {
                Ok(()) => log = load(&path, MAX_BYTES)?,
                Err(e) => warning = Some(format!("Not saved to the record: {e}")),
            }
        }
        Ok((path.clone(), log, warning))
    })
}

/// The lines one page of the Landed view adds: changes not seen before, corrections to those seen, and coverage.
fn page_lines(
    log: &Log,
    landed: &Landed,
    from: Option<&str>,
    repo: Option<&str>,
    now: i64,
) -> Vec<(&'static str, Value)> {
    let known = entries(log).0;
    let whole = landed.github != "partial";
    // every recorded commit id, its own entry winning over one that only lists it
    let mut by_sha: HashMap<&str, &Facts> = HashMap::new();
    for c in &known {
        for s in &c.facts.also {
            by_sha.entry(s).or_insert(&c.facts);
        }
    }
    for c in &known {
        by_sha.insert(&c.facts.sha, &c.facts);
    }
    let mut lines = Vec::new();
    let mut seen = HashSet::new();
    // oldest first, so that the file reads forward in time
    for row in landed.rows.iter().rev() {
        let new = facts_of(row);
        if !seen.insert(new.sha.clone()) {
            continue;
        }
        match by_sha.get(new.sha.as_str()) {
            None => lines.push(("landed", json!(new))),
            Some(old) if old.sha == new.sha => {
                let changes = differences(old, &corrected(old, &new, row.unconfirmed, whole));
                if !changes.is_empty() {
                    lines.push(changed(&old.sha, changes));
                }
            }
            // another commit of a change already recorded, as git alone lists a rebase merge
            Some(_) => continue,
        }
        if new.how.kind == "unknown" {
            continue;
        }
        // commits recorded on their own that turn out to belong to this change
        for s in &new.also {
            let alone = known
                .iter()
                .any(|c| c.facts.sha == *s && c.facts.part_of.is_none());
            if alone {
                let mut changes = Map::new();
                changes.insert("partOf".into(), json!({ "old": null, "new": new.sha }));
                lines.push(changed(s, changes));
            }
        }
    }
    lines.extend(read_line(log, landed, from, repo, now).map(|d| ("read", d)));
    lines
}

fn empty_status(path: &Path, warning: String) -> Status {
    status_of(path, &Log::default(), Some(warning))
}

/// What is said when the app has no data folder to keep the record in.
pub fn unavailable(why: &str) -> Status {
    empty_status(Path::new(""), format!("Not saved to the record: {why}"))
}

/// Save what one page of the Landed view showed. It never fails: what could not be saved is said in `warning`.
pub fn record_page(
    data_dir: &Path,
    project: &Project,
    landed: &Landed,
    from: Option<&str>,
    now: i64,
) -> Status {
    let key = key_of(project);
    let path = record_dir(data_dir).join(record_name(&key));
    let repo = slug_of(project);
    // commits that may never have landed are not saved: a line can never be taken back
    let unsure = landed.notes.contains(&NO_DEFAULT);
    locked(&path, || {
        let log = load(&path, MAX_BYTES)?;
        let mut lines = if unsure {
            vec![]
        } else {
            page_lines(&log, landed, from, repo.as_deref(), now)
        };
        lines.extend(unrecorded_runs(data_dir, &key, &log));
        let failed = append(&path, &log, &lines, now)
            .err()
            .map(|e| format!("Not saved to the record: {e}"))
            .or_else(|| {
                unsure.then(|| {
                    "These commits were not saved to the record: the default branch could not be told, so they may not have landed".to_string()
                })
            });
        let log = load(&path, MAX_BYTES)?;
        Ok(status_of(&path, &log, failed))
    })
    .unwrap_or_else(|e| empty_status(&path, format!("Not saved to the record: {e}")))
}

/// Save the changed files of one row, read when it was opened. A row that is not recorded is left alone.
/// Returns why it was not saved.
pub fn record_files(
    data_dir: &Path,
    project: &Project,
    sha: &str,
    files: &Files,
    now: i64,
) -> Option<String> {
    let new = files_fact(files)?;
    let path = record_file(data_dir, project);
    locked(&path, || {
        let log = load(&path, MAX_BYTES)?;
        let known = entries(&log).0;
        let Some(old) = known.iter().map(|c| &c.facts).find(|f| f.sha == sha) else {
            return Ok(());
        };
        let mut next = old.clone();
        next.files = better_files(&old.files, Some(new));
        let changes = differences(old, &next);
        if changes.is_empty() {
            return Ok(());
        }
        append(&path, &log, &[changed(sha, changes)], now)
    })
    .err()
    .map(|e| format!("Not saved to the record: {e}"))
}

/// Save a run approval.
pub fn record_approval(
    data_dir: &Path,
    project: &Project,
    run: &RunRecord,
    now: i64,
) -> Result<(), String> {
    record_approval_at(&record_file(data_dir, project), run, now)
}

/// As [`record_approval`], for a checked-out project known only by its folder.
pub fn record_approval_in(
    data_dir: &Path,
    project_dir: &Path,
    run: &RunRecord,
    now: i64,
) -> Result<(), String> {
    record_approval_at(&file_in(data_dir, project_dir), run, now)
}

/// The record of a checked-out project known only by its folder, or by the folder of one of its worktrees.
pub(crate) fn file_in(data_dir: &Path, dir: &Path) -> PathBuf {
    record_dir(data_dir).join(record_name(&main_root(dir)))
}

fn record_approval_at(path: &Path, run: &RunRecord, now: i64) -> Result<(), String> {
    let new = approval_of(run, false);
    locked(path, || {
        let log = load(path, MAX_BYTES)?;
        if entries(&log).1.iter().any(|a| same_run(a, &new)) {
            return Ok(());
        }
        append(path, &log, &[("approved", json!(new))], now)
    })
}

/// Add the line that `make` works out from the record as it is now, if any, and return the record after it.
pub(crate) fn add_line(
    path: &Path,
    now: i64,
    make: impl FnOnce(&Log) -> Result<Option<(&'static str, Value)>, String>,
) -> Result<Log, String> {
    locked(path, || {
        let log = load(path, MAX_BYTES)?;
        let Some(line) = make(&log)? else {
            return Ok(log);
        };
        append(path, &log, &[line], now)?;
        load(path, MAX_BYTES)
    })
}

/// Everything recorded, newest first, a page at a time. Works offline.
pub fn page(data_dir: &Path, project: &Project, offset: u32, now: i64) -> Page {
    match open_record(data_dir, project, now) {
        Ok((path, log, warning)) => {
            let status = status_of(&path, &log, warning);
            let (changes, approvals) = entries(&log);
            let mut all: Vec<Entry> = changes
                .into_iter()
                .map(|c| Entry::Change(Box::new(c)))
                .chain(approvals.into_iter().map(Entry::Approval))
                .collect();
            all.sort_by_key(|e| std::cmp::Reverse(e.time()));
            let total = all.len() as u32;
            let entries: Vec<Entry> = all.into_iter().skip(offset as usize).take(PAGE).collect();
            let end = offset.saturating_add(entries.len() as u32);
            Page {
                status,
                entries,
                total,
                next: (end < total).then_some(end),
            }
        }
        Err(e) => Page {
            status: empty_status(
                &record_file(data_dir, project),
                format!("The record could not be read: {e}"),
            ),
            entries: vec![],
            total: 0,
            next: None,
        },
    }
}

#[cfg(test)]
#[path = "record_tests.rs"]
mod tests;
