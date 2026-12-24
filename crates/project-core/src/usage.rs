//! Optional usage-log readers: total the token usage an AI coding tool recorded for a project in a time window.
//!
//! This is the one place the app reads files outside the project, so it is deliberately narrow:
//! - the folders per tool are derived from the project path and the repository's own worktree list (never typed in), at most
//!   [`MAX_FOLDERS`], and all shown to the owner before anything is read; the reader opens exactly that list and nothing else;
//! - read-only, symbolic links are not followed, size and count limits apply;
//! - only the usage numbers, the timestamp, the message id, the working folder and the name of the model are kept. Message
//!   text is never stored, copied, logged or returned, and a model's name only when it looks like one ([`is_model_name`]).
//!
//! Add a tool by implementing [`UsageSource`] and listing it in [`sources`].

use crate::git;
use crate::sessions::Session;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const MAX_FILES: usize = 2000;
const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;
/// Most log folders read for one project (the main folder plus sibling worktrees). More are left out and the owner is told.
pub const MAX_FOLDERS: usize = 20;
/// How much of the end of a session's log is looked at for its model.
const TAIL: u64 = 1024 * 1024;

/// A model's name as the providers write them. Anything else could be any text, so it is not kept.
pub fn is_model_name(s: &str) -> bool {
    (1..=100).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.:/@[]".contains(&b))
}

/// What one model used.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ModelUse {
    /// `None`: the log names none, or not in a form that is kept.
    pub model: Option<String>,
    pub input: u64,
    pub output: u64,
    pub cache_creation: u64,
    pub cache_read: u64,
    pub messages: u32,
}

/// What was totalled. Cache reads are kept apart because they are priced very differently from fresh tokens.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UsageTotals {
    pub input: u64,
    pub output: u64,
    pub cache_creation: u64,
    pub cache_read: u64,
    pub messages: u32,
    pub sessions: u32,
    pub files_skipped: u32,
    /// The same numbers for each model, by name. Messages without any usage are left out.
    #[serde(default)]
    pub by_model: Vec<ModelUse>,
}

impl UsageTotals {
    /// Tokens that are not cache reads: the figure stored as the run's measured tokens.
    pub fn billable_tokens(&self) -> u64 {
        self.input + self.output + self.cache_creation
    }
}

/// The folders a reader would open, in the order they are read. `total` counts every folder found; `capped` is true when some were left out.
#[derive(Serialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FolderList {
    pub paths: Vec<PathBuf>,
    pub total: usize,
    pub capped: bool,
}

/// A tool whose usage logs can be read.
pub trait UsageSource: Send + Sync {
    fn id(&self) -> &'static str;
    fn name(&self) -> &'static str;
    /// The exact folders that would be read for this project (its own and its sibling git worktrees'). Shown to the owner before they opt in.
    fn folders(&self, project: &Path) -> FolderList;
    /// Total usage for the project at or after `since` and, when given, at or before `until` (`YYYY-MM-DDTHH:MM:SS`, UTC),
    /// reading exactly the folders [`UsageSource::folders`] lists.
    fn read(&self, project: &Path, since: &str, until: Option<&str>)
        -> Result<UsageTotals, String>;
    /// The model of the session's last answer. `None` when its log is not in one of the listed folders or names none.
    fn session_model(&self, project: &Path, session: &Session) -> Option<String>;
}

/// Every tool the app can read. Claude Code is the first; others are added here.
pub fn sources() -> Vec<Box<dyn UsageSource>> {
    vec![Box::new(ClaudeCode {
        root: default_claude_root(),
    })]
}

pub fn source(id: &str) -> Option<Box<dyn UsageSource>> {
    sources().into_iter().find(|s| s.id() == id)
}

fn default_claude_root() -> PathBuf {
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_default();
    Path::new(&home).join(".claude").join("projects")
}

/// Claude Code keeps one folder per working directory, named by replacing every character that is not a letter or digit with `-`.
fn encode_dir(project: &Path) -> String {
    project
        .to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

pub struct ClaudeCode {
    pub root: PathBuf,
}

#[derive(Deserialize)]
struct Usage {
    #[serde(default)]
    input_tokens: u64,
    #[serde(default)]
    output_tokens: u64,
    #[serde(default)]
    cache_creation_input_tokens: u64,
    #[serde(default)]
    cache_read_input_tokens: u64,
}

#[derive(Deserialize)]
struct Msg {
    id: Option<String>,
    model: Option<String>,
    usage: Option<Usage>,
}

/// The only fields of a log line that are looked at. Everything else, message text included, is skipped by the parser.
#[derive(Deserialize)]
struct Line {
    #[serde(rename = "type")]
    kind: Option<String>,
    timestamp: Option<String>,
    cwd: Option<String>,
    message: Option<Msg>,
}

/// The working folders of every git worktree of the repo that holds `project`, from one fixed read-only `git worktree list --porcelain`
/// with a time limit. Anything that is not a plain absolute path is dropped. Empty when git is missing or this is not a repository.
fn worktree_dirs(project: &Path) -> Vec<PathBuf> {
    let Some(bin) = git::find_bin("git") else {
        return Vec::new();
    };
    let Ok(out) = git::run_timeout(&bin, project, &["worktree", "list", "--porcelain"], 8) else {
        return Vec::new();
    };
    let mut dirs = Vec::new();
    let (mut cur, mut bare): (Option<PathBuf>, bool) = (None, false);
    let mut flush = |cur: &mut Option<PathBuf>, bare: &mut bool| {
        if let Some(p) = cur.take() {
            if !*bare {
                dirs.push(p);
            }
        }
        *bare = false;
    };
    for l in out.lines() {
        if let Some(x) = l.strip_prefix("worktree ") {
            flush(&mut cur, &mut bare);
            let p = PathBuf::from(x);
            if p.is_absolute() && !x.chars().any(|c| c.is_control()) {
                cur = Some(p);
            }
        } else if l == "bare" {
            bare = true;
        }
    }
    flush(&mut cur, &mut bare);
    dirs
}

/// `project` first, then the other worktrees, without repeats, cut to [`MAX_FOLDERS`].
fn working_dirs(project: &Path) -> (Vec<PathBuf>, usize) {
    let canon = |p: &Path| fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let mut all = vec![project.to_path_buf()];
    let mut seen = vec![canon(project)];
    for d in worktree_dirs(project) {
        let c = canon(&d);
        if !seen.contains(&c) {
            seen.push(c);
            all.push(d);
        }
    }
    let total = all.len();
    all.truncate(MAX_FOLDERS);
    (all, total)
}

fn same_or_inside(cwd: &str, project: &Path) -> bool {
    Path::new(cwd).starts_with(project)
}

impl ClaudeCode {
    fn folder_of(&self, dir: &Path) -> PathBuf {
        self.root.join(encode_dir(dir))
    }

    /// The folder list for exactly these working folders (already cut to the cap by the caller).
    fn list_for(&self, dirs: &[PathBuf], total: usize) -> FolderList {
        FolderList {
            paths: dirs.iter().map(|d| self.folder_of(d)).collect(),
            total,
            capped: total > dirs.len(),
        }
    }

    /// Total usage across the log folders of exactly these working folders. A message id is counted once however many files or folders hold it.
    fn read_dirs(&self, dirs: &[PathBuf], since: &str, until: Option<&str>) -> UsageTotals {
        let mut out = UsageTotals::default();
        let since: String = since.chars().take(19).collect();
        let until: Option<String> = until.map(|u| u.chars().take(19).collect());
        // one message can span several lines with the same usage: count each message id once, at its largest
        let mut by_msg: HashMap<String, (Usage, Option<String>)> = HashMap::new();
        let mut sessions = 0;
        let mut files = 0;
        for project in dirs.iter().take(MAX_FOLDERS) {
            let Ok(rd) = fs::read_dir(self.folder_of(project)) else {
                continue;
            }; // no folder: the tool never ran here
            for e in rd.flatten() {
                let path = e.path();
                if path.extension().is_none_or(|x| x != "jsonl") {
                    continue;
                }
                let Ok(meta) = fs::symlink_metadata(&path) else {
                    continue;
                };
                if !meta.is_file() {
                    continue; // symbolic links and folders are not followed
                }
                files += 1;
                if files > MAX_FILES || meta.len() > MAX_FILE_BYTES {
                    out.files_skipped += 1;
                    continue;
                }
                let Ok(f) = fs::File::open(&path) else {
                    out.files_skipped += 1;
                    continue;
                };
                let mut used = false;
                for line in BufReader::new(f).lines().map_while(Result::ok) {
                    let Ok(l) = serde_json::from_str::<Line>(&line) else {
                        continue;
                    };
                    if l.kind.as_deref() != Some("assistant") {
                        continue;
                    }
                    let (Some(ts), Some(m)) = (l.timestamp, l.message) else {
                        continue;
                    };
                    let (Some(u), Some(id)) = (m.usage, m.id) else {
                        continue;
                    };
                    let ts: String = ts.chars().take(19).collect();
                    if ts < since || until.as_ref().is_some_and(|u| ts > *u) {
                        continue;
                    }
                    if l.cwd
                        .as_deref()
                        .is_some_and(|c| !same_or_inside(c, project))
                    {
                        continue; // a different folder that encodes to the same name
                    }
                    let keep = by_msg
                        .get(&id)
                        .is_none_or(|(old, _)| u.output_tokens >= old.output_tokens);
                    used = true;
                    if keep {
                        by_msg.insert(id, (u, m.model.filter(|m| is_model_name(m))));
                    }
                }
                if used {
                    sessions += 1;
                }
            }
        }
        let mut models: BTreeMap<Option<&str>, ModelUse> = BTreeMap::new();
        for (u, model) in by_msg.values() {
            let [i, o, c, r] = [
                u.input_tokens,
                u.output_tokens,
                u.cache_creation_input_tokens,
                u.cache_read_input_tokens,
            ];
            out.input += i;
            out.output += o;
            out.cache_creation += c;
            out.cache_read += r;
            // the tool writes such lines itself, for an error or a stop
            if [i, o, c, r] == [0; 4] {
                continue;
            }
            let of = models.entry(model.as_deref()).or_default();
            of.input += i;
            of.output += o;
            of.cache_creation += c;
            of.cache_read += r;
            of.messages += 1;
        }
        let named = |(model, n): (Option<&str>, ModelUse)| ModelUse {
            model: model.map(String::from),
            ..n
        };
        out.by_model = models.into_iter().map(named).collect();
        out.messages = by_msg.len() as u32;
        out.sessions = sessions;
        out
    }

    fn model_in(&self, dirs: &[PathBuf], session: &Session) -> Option<String> {
        let id = session.session_id.as_str();
        let plain = |b: u8| b.is_ascii_alphanumeric() || b == b'-';
        if id.is_empty() || !id.bytes().all(plain) {
            return None;
        }
        let real = |p: &Path| fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        let at = real(Path::new(&session.cwd));
        let dir = dirs.iter().take(MAX_FOLDERS).find(|d| real(d) == at)?;
        let path = self.folder_of(dir).join(format!("{id}.jsonl"));
        let meta = fs::symlink_metadata(&path).ok()?;
        if !meta.is_file() {
            return None;
        }
        let mut f = fs::File::open(&path).ok()?;
        f.seek(SeekFrom::Start(meta.len().saturating_sub(TAIL)))
            .ok()?;
        let mut end = Vec::new();
        f.take(TAIL).read_to_end(&mut end).ok()?;
        // the first line can be cut, and is then no JSON
        end.split(|b| *b == b'\n').rev().find_map(|line| {
            let l = serde_json::from_slice::<Line>(line).ok()?;
            (l.kind.as_deref() == Some("assistant")).then_some(())?;
            l.message?.model.filter(|m| is_model_name(m))
        })
    }
}

impl UsageSource for ClaudeCode {
    fn id(&self) -> &'static str {
        "claude-code"
    }
    fn name(&self) -> &'static str {
        "Claude Code"
    }
    fn folders(&self, project: &Path) -> FolderList {
        let (dirs, total) = working_dirs(project);
        self.list_for(&dirs, total)
    }
    fn read(
        &self,
        project: &Path,
        since: &str,
        until: Option<&str>,
    ) -> Result<UsageTotals, String> {
        let (dirs, _) = working_dirs(project);
        Ok(self.read_dirs(&dirs, since, until))
    }
    fn session_model(&self, project: &Path, session: &Session) -> Option<String> {
        self.model_in(&working_dirs(project).0, session)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(ts: &str, id: &str, out: u64, cwd: &str) -> String {
        let cwd = cwd.replace('\\', "\\\\"); // Windows paths hold backslashes, which JSON needs escaped
        format!(
            r#"{{"type":"assistant","timestamp":"{ts}","cwd":"{cwd}","message":{{"id":"{id}","content":[{{"type":"text","text":"SECRET CONVERSATION"}}],"usage":{{"input_tokens":10,"output_tokens":{out},"cache_creation_input_tokens":100,"cache_read_input_tokens":1000}}}}}}"#
        )
    }

    fn setup() -> (tempfile::TempDir, ClaudeCode, PathBuf) {
        let t = tempfile::tempdir().unwrap();
        let project = PathBuf::from("/work/my.app");
        let root = t.path().join("projects");
        fs::create_dir_all(root.join(encode_dir(&project))).unwrap();
        (t, ClaudeCode { root }, project)
    }

    #[test]
    fn the_folder_comes_from_the_project_path() {
        let c = ClaudeCode {
            root: PathBuf::from("/h/.claude/projects"),
        };
        assert_eq!(
            c.folders(Path::new("/Users/a/git/project-explorer")).paths,
            vec![PathBuf::from(
                "/h/.claude/projects/-Users-a-git-project-explorer"
            )]
        );
        assert_eq!(encode_dir(Path::new("/work/my.app")), "-work-my-app");
    }

    #[test]
    fn totals_the_window_counts_a_message_once_and_never_returns_text() {
        let (_t, c, project) = setup();
        let dir = &c.folders(&project).paths[0];
        let body = [
            line("2026-12-15T01:00:00.000Z", "old", 5, "/work/my.app"),
            line("2026-12-15T05:00:00.000Z", "m1", 20, "/work/my.app"),
            line("2026-12-15T05:00:01.000Z", "m1", 30, "/work/my.app"), // same message, later block: counted once, at its largest
            line("2026-12-15T06:00:00.000Z", "m2", 40, "/work/my.app/sub"),
            line("2026-12-15T06:00:00.000Z", "other", 99, "/work/my-app"), // encodes to the same folder, different project
            r#"{"type":"user","timestamp":"2026-12-15T06:00:00Z","message":{"content":"hi"}}"#
                .to_string(),
            "not json".to_string(),
        ]
        .join("\n");
        fs::write(dir.join("s1.jsonl"), body).unwrap();
        fs::write(dir.join("notes.txt"), "ignored").unwrap();
        let t = c.read(&project, "2026-12-15T04:31:14Z", None).unwrap();
        assert_eq!(
            (t.input, t.output, t.cache_creation, t.cache_read),
            (20, 70, 200, 2000)
        );
        assert_eq!((t.messages, t.sessions), (2, 1));
        assert_eq!(t.billable_tokens(), 290);
        assert!(!format!("{t:?}").contains("SECRET"));
    }

    fn of_model(ts: &str, id: &str, model: &str, cwd: &str) -> String {
        line(ts, id, 5, cwd).replace(
            r#""message":{"#,
            &format!(r#""message":{{"model":"{model}","#),
        )
    }

    #[test]
    fn the_numbers_are_split_by_model_and_other_text_is_no_name() {
        let (_t, c, project) = setup();
        let dir = &c.folders(&project).paths[0];
        let ts = "2026-12-15T05:00:00.000Z";
        let nothing = r#"{"type":"assistant","timestamp":"2026-12-15T05:00:00Z","message":{"id":"e","model":"<synthetic>","usage":{}}}"#;
        let body = [
            of_model(ts, "a", "claude-x", "/work/my.app"),
            of_model(ts, "b", "claude-x", "/work/my.app"),
            of_model(ts, "c", "claude-y[1m]", "/work/my.app"),
            of_model(ts, "d", "a SECRET sentence", "/work/my.app"),
            nothing.to_string(),
        ];
        fs::write(dir.join("s1.jsonl"), body.join("\n")).unwrap();
        let t = c.read(&project, "2026-12-15T04:00:00Z", None).unwrap();
        let got: Vec<_> = t
            .by_model
            .iter()
            .map(|m| (m.model.as_deref(), m.output, m.messages))
            .collect();
        assert_eq!(
            got,
            [
                (None, 5, 1),
                (Some("claude-x"), 10, 2),
                (Some("claude-y[1m]"), 5, 1)
            ]
        );
        assert_eq!(t.by_model.iter().map(|m| m.input).sum::<u64>(), t.input);
        assert!(!format!("{t:?}").contains("SECRET"));
    }

    #[test]
    fn a_session_has_the_model_of_its_last_answer() {
        let (_t, c, project) = setup();
        let dir = &c.folders(&project).paths[0];
        let ts = "2026-12-15T05:00:00.000Z";
        let body = [
            of_model(ts, "a", "claude-x", "/work/my.app"),
            of_model(ts, "b", "claude-y", "/work/my.app"),
            of_model(ts, "c", "<synthetic>", "/work/my.app"),
            r#"{"type":"user","message":{"content":"claude-z"}}"#.into(),
        ];
        fs::write(dir.join("s-1.jsonl"), body.join("\n")).unwrap();
        let dirs = [project];
        let of = |id: &str, cwd: &str| {
            let session = Session {
                pid: 1,
                cwd: cwd.into(),
                name: String::new(),
                session_id: id.into(),
                started_at_ms: 0,
                status: String::new(),
                waiting_for: None,
            };
            c.model_in(&dirs, &session)
        };
        assert_eq!(of("s-1", "/work/my.app").as_deref(), Some("claude-y"));
        // a folder that is not on the list, no such log, and ids that are no file name
        for (id, cwd) in [
            ("s-1", "/work/my.app/sub"),
            ("s-1", "/work/my-app"),
            ("s-2", "/work/my.app"),
            ("", "/work/my.app"),
            ("../s-1", "/work/my.app"),
        ] {
            assert_eq!(of(id, cwd), None, "{id} {cwd}");
        }
    }

    #[test]
    fn a_missing_folder_is_zero() {
        let (_t, c, _project) = setup();
        assert_eq!(
            c.read(Path::new("/nowhere"), "2026-01-01T00:00:00", None)
                .unwrap(),
            UsageTotals::default()
        );
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_not_followed() {
        let (t, c, project) = setup();
        let dir = &c.folders(&project).paths[0];
        let outside = t.path().join("outside.jsonl");
        fs::write(
            &outside,
            line("2026-12-15T05:00:00Z", "x", 1, "/work/my.app"),
        )
        .unwrap();
        std::os::unix::fs::symlink(&outside, dir.join("link.jsonl")).unwrap();
        assert_eq!(
            c.read(&project, "2026-01-01T00:00:00", None)
                .unwrap()
                .messages,
            0
        );
    }

    #[test]
    fn a_hostile_project_path_cannot_point_the_reader_outside_its_root() {
        let c = ClaudeCode {
            root: PathBuf::from("/h/.claude/projects"),
        };
        for evil in [
            "/a/../../etc",
            "/a/b/../../../.ssh",
            "C:\\Users\\x\\..\\..",
            "/a/\u{0}b/%2e%2e",
        ] {
            let f = c.folders(Path::new(evil)).paths;
            assert_eq!(f.len(), 1);
            assert_eq!(
                f[0].parent(),
                Some(Path::new("/h/.claude/projects")),
                "{evil}"
            );
            let name = f[0].file_name().unwrap().to_string_lossy().into_owned();
            assert!(
                name.chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == '-'),
                "{name}"
            );
        }
    }

    #[test]
    fn oversized_files_and_non_log_files_are_skipped_not_read() {
        let (_t, c, project) = setup();
        let dir = &c.folders(&project).paths[0];
        let f = fs::File::create(dir.join("huge.jsonl")).unwrap();
        f.set_len(MAX_FILE_BYTES + 1).unwrap(); // sparse: nothing is written
        fs::write(
            dir.join("s.jsonl"),
            line("2026-12-15T05:00:00Z", "m", 7, "/work/my.app"),
        )
        .unwrap();
        fs::write(
            dir.join("s.json"),
            line("2026-12-15T05:00:00Z", "z", 7, "/work/my.app"),
        )
        .unwrap();
        let t = c.read(&project, "2026-12-15T00:00:00", None).unwrap();
        assert_eq!((t.messages, t.output, t.files_skipped), (1, 7, 1));
    }

    fn write_log(c: &ClaudeCode, dir: &Path, file: &str, lines: &[String]) {
        let f = c.folder_of(dir);
        fs::create_dir_all(&f).unwrap();
        fs::write(f.join(file), lines.join("\n")).unwrap();
    }

    #[test]
    fn the_end_time_leaves_out_later_messages() {
        let (_t, c, project) = setup();
        let p = project.to_string_lossy().into_owned();
        let dir = &c.folders(&project).paths[0];
        let body = [
            line("2026-12-15T05:00:00.000Z", "a", 1, &p),
            line("2026-12-15T06:00:00.000Z", "b", 2, &p), // exactly at the end: kept
            line("2026-12-15T06:00:01.000Z", "c", 4, &p), // after the end: left out
        ]
        .join("\n");
        fs::write(dir.join("s.jsonl"), body).unwrap();
        let t = c
            .read(
                &project,
                "2026-12-15T00:00:00Z",
                Some("2026-12-15T06:00:00Z"),
            )
            .unwrap();
        assert_eq!((t.messages, t.output), (2, 3));
        assert_eq!(
            c.read(&project, "2026-12-15T00:00:00Z", None)
                .unwrap()
                .output,
            7
        );
    }

    #[test]
    fn sibling_worktree_folders_are_read_and_a_shared_message_counts_once() {
        let (_t, c, project) = setup();
        let sib = PathBuf::from("/work/my.app-wt");
        let (p, s) = (
            project.to_string_lossy().into_owned(),
            sib.to_string_lossy().into_owned(),
        );
        write_log(
            &c,
            &project,
            "a.jsonl",
            &[line("2026-12-15T05:00:00Z", "m1", 10, &p)],
        );
        write_log(
            &c,
            &sib,
            "b.jsonl",
            &[
                line("2026-12-15T05:10:00Z", "m2", 20, &s),
                line("2026-12-15T05:00:00Z", "m1", 10, &s),
            ],
        );
        let dirs = [project.clone(), sib.clone()];
        let t = c.read_dirs(&dirs, "2026-12-15T00:00:00Z", None);
        assert_eq!((t.messages, t.output, t.sessions), (2, 30, 2)); // m1 in both folders counts once
        assert_eq!(t.billable_tokens(), 2 * 10 + 30 + 2 * 100);
        // the main folder alone misses the sibling's work
        assert_eq!(
            c.read_dirs(&dirs[..1], "2026-12-15T00:00:00Z", None)
                .messages,
            1
        );
        // a log in the sibling folder whose working folder is elsewhere is ignored
        write_log(
            &c,
            &sib,
            "c.jsonl",
            &[line("2026-12-15T05:00:00Z", "z", 5, "/elsewhere")],
        );
        assert_eq!(c.read_dirs(&dirs, "2026-12-15T00:00:00Z", None).messages, 2);
    }

    #[test]
    fn the_folder_list_is_capped_and_a_folder_off_the_list_is_never_read() {
        let (_t, c, project) = setup();
        let dirs: Vec<PathBuf> = (0..MAX_FOLDERS + 3)
            .map(|i| PathBuf::from(format!("/work/wt{i}")))
            .collect();
        for (i, d) in dirs.iter().enumerate() {
            write_log(
                &c,
                d,
                "s.jsonl",
                &[line(
                    "2026-12-15T05:00:00Z",
                    &format!("m{i}"),
                    1,
                    &d.to_string_lossy(),
                )],
            );
        }
        let shown = &dirs[..MAX_FOLDERS];
        let list = c.list_for(shown, dirs.len());
        assert_eq!(
            (list.paths.len(), list.total, list.capped),
            (MAX_FOLDERS, MAX_FOLDERS + 3, true)
        );
        assert!(!c.list_for(&dirs[..2], 2).capped);
        // even handed the longer list, the reader opens only the first MAX_FOLDERS
        assert_eq!(
            c.read_dirs(&dirs, "2026-12-15T00:00:00Z", None).messages as usize,
            MAX_FOLDERS
        );
        // and a folder that is not in the list at all contributes nothing
        let t = c.read_dirs(&[project], "2026-12-15T00:00:00Z", None);
        assert_eq!(t.messages, 0);
    }

    #[test]
    fn real_git_worktrees_are_found_and_listed_for_review() {
        if git::find_bin("git").is_none() {
            return;
        }
        let t = tempfile::tempdir().unwrap();
        // canonical (macOS reports /private/var), without the \\?\ prefix Windows adds, which git rejects
        let base = PathBuf::from(
            fs::canonicalize(t.path())
                .unwrap()
                .to_string_lossy()
                .trim_start_matches(r"\\?\"),
        );
        let main = base.join("repo");
        let wt = base.join("repo-wt");
        fs::create_dir_all(&main).unwrap();
        let g = |args: &[&str]| git::run(&main, args).unwrap();
        g(&["init", "-q"]);
        g(&[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "i",
        ]);
        g(&["worktree", "add", "-q", wt.to_str().unwrap(), "-b", "side"]);
        let c = ClaudeCode {
            root: t.path().join("projects"),
        };
        let list = c.folders(&main);
        assert_eq!(list.paths, vec![c.folder_of(&main), c.folder_of(&wt)]);
        assert!(!list.capped);
        // the same list is what is read
        let (p, w) = (
            main.to_string_lossy().into_owned(),
            wt.to_string_lossy().into_owned(),
        );
        write_log(
            &c,
            &main,
            "a.jsonl",
            &[line("2026-12-15T05:00:00Z", "m1", 1, &p)],
        );
        write_log(
            &c,
            &wt,
            "b.jsonl",
            &[line("2026-12-15T05:00:00Z", "m2", 2, &w)],
        );
        assert_eq!(
            c.read(&main, "2026-12-15T00:00:00Z", None)
                .unwrap()
                .messages,
            2
        );
    }

    #[test]
    fn sources_are_listed_by_id() {
        assert_eq!(source("claude-code").unwrap().name(), "Claude Code");
        assert!(source("nope").is_none());
    }
}
