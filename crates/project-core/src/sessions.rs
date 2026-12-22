//! Live AI-tool sessions, read from `claude agents --json`. This is the one documented exception to
//! "core only runs `git` and `gh`": a single fixed command with fixed arguments, read-only, with a time
//! limit. It lists sessions (folder, name, state, process id) and nothing else: no transcript, no output
//! and no prompt is read or copied, and nothing is written. Other tools are not covered yet.

use crate::git::{find_bin, run_timeout};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The only arguments this module ever passes to the tool.
pub const ARGS: [&str; 2] = ["agents", "--json"];
const TIMEOUT_SECS: u64 = 6;
const MAX_JSON: usize = 1_000_000;
const MAX_SESSIONS: usize = 200;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub pid: u32,
    pub cwd: String,
    pub name: String,
    pub session_id: String,
    pub started_at_ms: i64,
    /// `busy`, `idle`, `waiting` (needs you), or `unknown` for a value this app does not know.
    pub status: String,
    /// Why it is waiting for you, when the tool says.
    pub waiting_for: Option<String>,
}

fn text(v: &serde_json::Value, k: &str) -> Option<String> {
    v.get(k)
        .and_then(|x| x.as_str())
        .map(|s| s.chars().filter(|c| !c.is_control()).take(200).collect())
}

/// Read the tool's JSON. Entries without a process id and a folder are skipped, and an unexpected shape
/// is an error rather than a guess.
pub fn parse(json: &str) -> Result<Vec<Session>, String> {
    if json.len() > MAX_JSON {
        return Err("the session list is too large to read".into());
    }
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| format!("not JSON: {e}"))?;
    let arr = v.as_array().ok_or("expected a list of sessions")?;
    let mut out = Vec::new();
    for e in arr.iter().take(MAX_SESSIONS) {
        let (Some(pid), Some(cwd)) = (e.get("pid").and_then(|x| x.as_u64()), text(e, "cwd")) else {
            continue;
        };
        let status = match text(e, "status").as_deref() {
            Some("busy") => "busy",
            Some("idle") => "idle",
            Some("waiting") => "waiting",
            _ => "unknown",
        };
        out.push(Session {
            pid: pid as u32,
            cwd,
            name: text(e, "name").unwrap_or_default(),
            session_id: text(e, "sessionId").unwrap_or_default(),
            started_at_ms: e.get("startedAt").and_then(|x| x.as_i64()).unwrap_or(0),
            status: status.into(),
            waiting_for: text(e, "waitingFor").filter(|s| !s.is_empty()),
        });
    }
    Ok(out)
}

/// Sessions whose folder is the project or inside it, newest first.
pub fn for_project(all: &[Session], project: &Path) -> Vec<Session> {
    let root = std::fs::canonicalize(project).unwrap_or_else(|_| project.to_path_buf());
    let mut v: Vec<Session> = all
        .iter()
        .filter(|s| {
            let cwd = PathBuf::from(&s.cwd);
            let cwd = std::fs::canonicalize(&cwd).unwrap_or(cwd);
            cwd.starts_with(&root)
        })
        .cloned()
        .collect();
    v.sort_by_key(|s| std::cmp::Reverse(s.started_at_ms));
    v
}

/// Run `claude agents --json`. `Ok(None)` means the tool is not installed.
pub fn list() -> Result<Option<Vec<Session>>, String> {
    let Some(bin) = find_bin("claude") else {
        return Ok(None);
    };
    let out = run_timeout(&bin, &std::env::temp_dir(), &ARGS, TIMEOUT_SECS)?;
    parse(&out).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"[
      {"pid":61591,"cwd":"/g/app","kind":"interactive","startedAt":1797356327740,"sessionId":"s1","name":"Work queue","status":"busy"},
      {"pid":61698,"cwd":"/g/app/sub","kind":"interactive","startedAt":1797356329224,"sessionId":"s2","name":"Other","status":"waiting","waitingFor":"approve a command"},
      {"pid":7,"cwd":"/g/other","startedAt":1,"sessionId":"s3","name":"x","status":"something new"},
      {"cwd":"/g/app","name":"no pid"},
      {"pid":9}
    ]"#;

    #[test]
    fn reads_the_fields_and_skips_incomplete_entries() {
        let s = parse(SAMPLE).unwrap();
        assert_eq!(s.len(), 3);
        assert_eq!(
            (s[0].pid, s[0].status.as_str(), s[0].name.as_str()),
            (61591, "busy", "Work queue")
        );
        assert_eq!(s[1].status, "waiting");
        assert_eq!(s[1].waiting_for.as_deref(), Some("approve a command"));
        assert_eq!(
            s[2].status, "unknown",
            "a state this app does not know is not guessed"
        );
    }

    #[test]
    fn a_wrong_shape_is_an_error() {
        assert!(parse("{}").is_err());
        assert!(parse("not json").is_err());
        assert!(parse(&format!("[{}]", " ".repeat(MAX_JSON))).is_err());
    }

    #[test]
    fn control_characters_and_long_text_are_cleaned() {
        let s = parse(&format!(
            r#"[{{"pid":1,"cwd":"/p","name":"a\u001b[31mb\n{}","status":"idle"}}]"#,
            "x".repeat(500)
        ))
        .unwrap();
        assert!(!s[0].name.contains('\u{1b}') && !s[0].name.contains('\n'));
        assert!(s[0].name.chars().count() <= 200);
    }

    #[test]
    fn matches_the_project_folder_and_folders_inside_it_only() {
        let d = std::env::temp_dir().join(format!("pe-sess-{}", std::process::id()));
        std::fs::create_dir_all(d.join("app/sub")).unwrap();
        std::fs::create_dir_all(d.join("app-two")).unwrap();
        let mk = |cwd: PathBuf, t: i64| Session {
            pid: 1,
            cwd: cwd.to_string_lossy().into(),
            name: String::new(),
            session_id: String::new(),
            started_at_ms: t,
            status: "idle".into(),
            waiting_for: None,
        };
        let all = vec![
            mk(d.join("app"), 1),
            mk(d.join("app/sub"), 2),
            mk(d.join("app-two"), 3),
        ];
        let got = for_project(&all, &d.join("app"));
        assert_eq!(
            got.iter().map(|s| s.started_at_ms).collect::<Vec<_>>(),
            vec![2, 1],
            "newest first, and app-two is not inside app"
        );
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn the_command_is_fixed() {
        assert_eq!(ARGS, ["agents", "--json"]);
    }
}
