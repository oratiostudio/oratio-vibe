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

/// A folder that sessions of a project can be in.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    /// `Project::path`.
    pub project: String,
    pub branch: Option<String>,
    folder: PathBuf,
    /// Which project a folder goes to when several checkouts of one repository are projects: the one it is itself, else
    /// the one that is the main checkout.
    rank: u8,
}

impl Place {
    pub fn folder(&self) -> &Path {
        &self.folder
    }
}

fn real(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// The project's folder and its worktrees, those outside the folder included.
pub fn places(project: &str) -> Vec<Place> {
    let root = real(Path::new(project));
    let all = crate::changes::checkouts(&root);
    let main = all.first().is_some_and(|(p, _)| real(p) == root);
    all.into_iter()
        .map(|(folder, branch)| {
            let folder = real(&folder);
            Place {
                project: project.to_string(),
                branch,
                rank: if folder == root { 2 } else { u8::from(main) },
                folder,
            }
        })
        .collect()
}

/// The innermost of these that the folder is in.
pub fn place<'a>(cwd: &str, places: &'a [Place]) -> Option<&'a Place> {
    let cwd = real(Path::new(cwd));
    places
        .iter()
        .filter(|p| cwd.starts_with(&p.folder))
        .max_by_key(|p| (p.folder.components().count(), p.rank))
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

    fn git(dir: &Path, args: &[&str]) {
        let mut all = vec!["-c", "user.name=t", "-c", "user.email=t@example.invalid"];
        all.extend(args);
        crate::git::run(dir, &all).unwrap();
    }

    #[test]
    fn a_session_goes_to_the_innermost_worktree_it_is_in() {
        let t = tempfile::tempdir().unwrap();
        let app = t.path().join("app");
        for d in ["app/sub", "app-two", "plain/x"] {
            std::fs::create_dir_all(t.path().join(d)).unwrap();
        }
        git(&app, &["init", "-q", "-b", "main"]);
        git(&app, &["commit", "-q", "--allow-empty", "-m", "x"]);
        git(&app, &["worktree", "add", "-q", "-b", "in/side", "trees/a"]);
        git(
            &app,
            &["worktree", "add", "-q", "-b", "out", "../elsewhere"],
        );
        git(&app, &["worktree", "add", "-q", "--detach", "../loose"]);
        let path = |d: &str| t.path().join(d).to_string_lossy().into_owned();
        let (app, plain, side) = (path("app"), path("plain"), path("elsewhere"));
        let mut all = places(&app);
        all.extend(places(&plain));
        let at = |all: &[Place], d: &str| {
            place(&path(d), all).map(|p| (p.project.clone(), p.branch.clone()))
        };
        let on = |p: &str, b: Option<&str>| Some((p.to_string(), b.map(String::from)));
        assert_eq!(at(&all, "app/sub"), on(&app, Some("main")));
        assert_eq!(at(&all, "app/trees/a"), on(&app, Some("in/side")));
        assert_eq!(at(&all, "elsewhere"), on(&app, Some("out")));
        assert_eq!(at(&all, "loose"), on(&app, None));
        assert_eq!(at(&all, "plain/x"), on(&plain, None));
        assert_eq!(at(&all, "app-two"), None);

        // seen from a worktree, the main checkout is first too, and keeps the other worktrees in either order
        let from_side = places(&side);
        assert_eq!(from_side[0].folder, Path::new(&real(Path::new(&app))));
        assert_eq!(at(&from_side, "app/sub"), on(&side, Some("main")));
        for all in [
            [places(&app), places(&side)].concat(),
            [places(&side), places(&app)].concat(),
        ] {
            assert_eq!(at(&all, "loose"), on(&app, None));
        }

        // another repository where a worktree was, which git still lists
        std::fs::remove_dir_all(t.path().join("loose")).unwrap();
        std::fs::create_dir_all(t.path().join("loose")).unwrap();
        git(&t.path().join("loose"), &["init", "-q"]);
        assert_eq!(at(&places(&app), "loose"), None);

        // a worktree that is a project of its own keeps its sessions; the others stay with the main checkout
        let mut all = places(&side);
        all.extend(places(&app));
        assert_eq!(at(&all, "elsewhere"), on(&side, Some("out")));
        assert_eq!(at(&all, "app/trees/a"), on(&app, Some("in/side")));
        assert_eq!(at(&all, "app"), on(&app, Some("main")));
        all.reverse();
        assert_eq!(at(&all, "elsewhere"), on(&side, Some("out")));
    }

    #[test]
    fn the_command_is_fixed() {
        assert_eq!(ARGS, ["agents", "--json"]);
    }
}
