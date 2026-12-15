//! Optional usage-log readers: total the token usage an AI coding tool recorded for a project in a time window.
//!
//! This is the one place the app reads files outside the project, so it is deliberately narrow:
//! - one folder per tool, derived from the project path (never typed in), and shown to the owner before anything is read;
//! - read-only, symbolic links are not followed, size and count limits apply;
//! - only the usage numbers, the timestamp, the message id and the working folder are kept. Message text is never stored,
//!   copied, logged or returned.
//!
//! Add a tool by implementing [`UsageSource`] and listing it in [`sources`].

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

const MAX_FILES: usize = 2000;
const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;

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
}

impl UsageTotals {
    /// Tokens that are not cache reads: the figure stored as the run's measured tokens.
    pub fn billable_tokens(&self) -> u64 {
        self.input + self.output + self.cache_creation
    }
}

/// A tool whose usage logs can be read.
pub trait UsageSource: Send + Sync {
    fn id(&self) -> &'static str;
    fn name(&self) -> &'static str;
    /// The exact folders that would be read for this project. Shown to the owner before they opt in.
    fn folders(&self, project: &Path) -> Vec<PathBuf>;
    /// Total usage for the project at or after `since` (`YYYY-MM-DDTHH:MM:SS`, UTC).
    fn read(&self, project: &Path, since: &str) -> Result<UsageTotals, String>;
}

/// Every tool the app can read. Claude Code is the first; others are added here.
pub fn sources() -> Vec<Box<dyn UsageSource>> {
    vec![Box::new(ClaudeCode { root: default_claude_root() })]
}

pub fn source(id: &str) -> Option<Box<dyn UsageSource>> {
    sources().into_iter().find(|s| s.id() == id)
}

fn default_claude_root() -> PathBuf {
    let home = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_default();
    Path::new(&home).join(".claude").join("projects")
}

/// Claude Code keeps one folder per working directory, named by replacing every character that is not a letter or digit with `-`.
fn encode_dir(project: &Path) -> String {
    project.to_string_lossy().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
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

fn same_or_inside(cwd: &str, project: &Path) -> bool {
    Path::new(cwd).starts_with(project)
}

impl UsageSource for ClaudeCode {
    fn id(&self) -> &'static str {
        "claude-code"
    }
    fn name(&self) -> &'static str {
        "Claude Code"
    }
    fn folders(&self, project: &Path) -> Vec<PathBuf> {
        vec![self.root.join(encode_dir(project))]
    }
    fn read(&self, project: &Path, since: &str) -> Result<UsageTotals, String> {
        let dir = &self.folders(project)[0];
        let mut out = UsageTotals::default();
        let Ok(rd) = fs::read_dir(dir) else { return Ok(out) }; // no folder: the tool never ran here
        let since: String = since.chars().take(19).collect();
        // one message can span several lines with the same usage: count each message id once, at its largest
        let mut by_msg: HashMap<String, Usage> = HashMap::new();
        let mut sessions = 0;
        let mut files = 0;
        for e in rd.flatten() {
            let path = e.path();
            if path.extension().is_none_or(|x| x != "jsonl") {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(&path) else { continue };
            if !meta.is_file() {
                continue; // symbolic links and folders are not followed
            }
            files += 1;
            if files > MAX_FILES || meta.len() > MAX_FILE_BYTES {
                out.files_skipped += 1;
                continue;
            }
            let Ok(f) = fs::File::open(&path) else { out.files_skipped += 1; continue };
            let mut used = false;
            for line in BufReader::new(f).lines().map_while(Result::ok) {
                let Ok(l) = serde_json::from_str::<Line>(&line) else { continue };
                if l.kind.as_deref() != Some("assistant") {
                    continue;
                }
                let (Some(ts), Some(m)) = (l.timestamp, l.message) else { continue };
                let (Some(u), Some(id)) = (m.usage, m.id) else { continue };
                if ts.chars().take(19).collect::<String>() < since {
                    continue;
                }
                if l.cwd.as_deref().is_some_and(|c| !same_or_inside(c, project)) {
                    continue; // a different folder that encodes to the same name
                }
                used = true;
                let key = format!("{}:{id}", path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
                let keep = by_msg.get(&key).is_none_or(|old| u.output_tokens >= old.output_tokens);
                if keep {
                    by_msg.insert(key, u);
                }
            }
            if used {
                sessions += 1;
            }
        }
        for u in by_msg.values() {
            out.input += u.input_tokens;
            out.output += u.output_tokens;
            out.cache_creation += u.cache_creation_input_tokens;
            out.cache_read += u.cache_read_input_tokens;
        }
        out.messages = by_msg.len() as u32;
        out.sessions = sessions;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(ts: &str, id: &str, out: u64, cwd: &str) -> String {
        format!(r#"{{"type":"assistant","timestamp":"{ts}","cwd":"{cwd}","message":{{"id":"{id}","content":[{{"type":"text","text":"SECRET CONVERSATION"}}],"usage":{{"input_tokens":10,"output_tokens":{out},"cache_creation_input_tokens":100,"cache_read_input_tokens":1000}}}}}}"#)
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
        let c = ClaudeCode { root: PathBuf::from("/h/.claude/projects") };
        assert_eq!(c.folders(Path::new("/Users/a/git/project-explorer")), vec![PathBuf::from("/h/.claude/projects/-Users-a-git-project-explorer")]);
        assert_eq!(encode_dir(Path::new("/work/my.app")), "-work-my-app");
    }

    #[test]
    fn totals_the_window_counts_a_message_once_and_never_returns_text() {
        let (_t, c, project) = setup();
        let dir = &c.folders(&project)[0];
        let body = [
            line("2026-12-15T01:00:00.000Z", "old", 5, "/work/my.app"),
            line("2026-12-15T05:00:00.000Z", "m1", 20, "/work/my.app"),
            line("2026-12-15T05:00:01.000Z", "m1", 30, "/work/my.app"), // same message, later block: counted once, at its largest
            line("2026-12-15T06:00:00.000Z", "m2", 40, "/work/my.app/sub"),
            line("2026-12-15T06:00:00.000Z", "other", 99, "/work/my-app"), // encodes to the same folder, different project
            r#"{"type":"user","timestamp":"2026-12-15T06:00:00Z","message":{"content":"hi"}}"#.to_string(),
            "not json".to_string(),
        ]
        .join("\n");
        fs::write(dir.join("s1.jsonl"), body).unwrap();
        fs::write(dir.join("notes.txt"), "ignored").unwrap();
        let t = c.read(&project, "2026-12-15T04:31:14Z").unwrap();
        assert_eq!((t.input, t.output, t.cache_creation, t.cache_read), (20, 70, 200, 2000));
        assert_eq!((t.messages, t.sessions), (2, 1));
        assert_eq!(t.billable_tokens(), 290);
        assert!(!format!("{t:?}").contains("SECRET"));
    }

    #[test]
    fn a_missing_folder_is_zero() {
        let (_t, c, _project) = setup();
        assert_eq!(c.read(Path::new("/nowhere"), "2026-01-01T00:00:00").unwrap(), UsageTotals::default());
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_not_followed() {
        let (t, c, project) = setup();
        let dir = &c.folders(&project)[0];
        let outside = t.path().join("outside.jsonl");
        fs::write(&outside, line("2026-12-15T05:00:00Z", "x", 1, "/work/my.app")).unwrap();
        std::os::unix::fs::symlink(&outside, dir.join("link.jsonl")).unwrap();
        assert_eq!(c.read(&project, "2026-01-01T00:00:00").unwrap().messages, 0);
    }

    #[test]
    fn a_hostile_project_path_cannot_point_the_reader_outside_its_root() {
        let c = ClaudeCode { root: PathBuf::from("/h/.claude/projects") };
        for evil in ["/a/../../etc", "/a/b/../../../.ssh", "C:\\Users\\x\\..\\..", "/a/\u{0}b/%2e%2e"] {
            let f = c.folders(Path::new(evil));
            assert_eq!(f.len(), 1);
            assert_eq!(f[0].parent(), Some(Path::new("/h/.claude/projects")), "{evil}");
            let name = f[0].file_name().unwrap().to_string_lossy().into_owned();
            assert!(name.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '-'), "{name}");
        }
    }

    #[test]
    fn oversized_files_and_non_log_files_are_skipped_not_read() {
        let (_t, c, project) = setup();
        let dir = &c.folders(&project)[0];
        let f = fs::File::create(dir.join("huge.jsonl")).unwrap();
        f.set_len(MAX_FILE_BYTES + 1).unwrap(); // sparse: nothing is written
        fs::write(dir.join("s.jsonl"), line("2026-12-15T05:00:00Z", "m", 7, "/work/my.app")).unwrap();
        fs::write(dir.join("s.json"), line("2026-12-15T05:00:00Z", "z", 7, "/work/my.app")).unwrap();
        let t = c.read(&project, "2026-12-15T00:00:00").unwrap();
        assert_eq!((t.messages, t.output, t.files_skipped), (1, 7, 1));
    }

    #[test]
    fn sources_are_listed_by_id() {
        assert_eq!(source("claude-code").unwrap().name(), "Claude Code");
        assert!(source("nope").is_none());
    }
}
