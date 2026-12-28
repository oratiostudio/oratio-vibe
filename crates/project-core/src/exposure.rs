//! Which projects may have cost figures in the MCP server and CLI output. Off for every project until the owner turns it on in
//! the app, which writes the list below to the app's data folder. The CLI and MCP server read it and fail closed: a missing,
//! unreadable or malformed file means "no project", never "all".

use std::fs;
use std::path::{Path, PathBuf};

pub const APP_IDENTIFIER: &str = "dev.project-explorer.app";

/// The app's data folder, the same one the desktop app writes to. In debug builds only, `PROJECT_EXPLORER_DATA` overrides it
/// so the tests can use a throwaway folder; a released binary ignores the variable, so a caller cannot use it to point the
/// allow lists somewhere else. The folder is still found through the usual home variables, so the lists are a default for
/// well-behaved callers, not a barrier against a program that controls its own environment or can read the files itself.
pub fn data_dir() -> Option<PathBuf> {
    data_dir_from(cfg!(debug_assertions), &|k| std::env::var(k).ok())
}

fn data_dir_from(allow_override: bool, env: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let var = |k: &str| env(k).filter(|v| !v.is_empty());
    if allow_override {
        if let Some(d) = env("PROJECT_EXPLORER_DATA") {
            return (!d.is_empty()).then(|| PathBuf::from(d));
        }
    }
    let home = var("HOME");
    if cfg!(target_os = "macos") {
        home.map(|h| {
            Path::new(&h)
                .join("Library/Application Support")
                .join(APP_IDENTIFIER)
        })
    } else if cfg!(windows) {
        var("APPDATA").map(|a| Path::new(&a).join(APP_IDENTIFIER))
    } else {
        var("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| home.map(|h| Path::new(&h).join(".local/share")))
            .map(|d| d.join(APP_IDENTIFIER))
    }
}

pub fn exposure_file(data_dir: &Path) -> PathBuf {
    data_dir.join("cost-exposure.json")
}

/// Project folders where the owner turned on guarded worktree cleanup. Same rules as the cost list: off for every project until
/// the owner turns it on in the app, and a missing, unreadable or malformed file means "no project".
pub fn cleanup_file(data_dir: &Path) -> PathBuf {
    data_dir.join("worktree-cleanup.json")
}

/// Project folders where the owner turned on "share private items": item text of a private or unknown-visibility repository may
/// then leave through the MCP server, the command line and exports. Same rules as the cost list, and a separate file.
pub fn share_file(data_dir: &Path) -> PathBuf {
    data_dir.join("share-private-items.json")
}

/// Project folders where the owner turned on "Edit items": the app may then change one row, or add rows, in a tracker file, or change a goal or what it will not do in a file of the
/// project, each on a click after a preview. Same rules as the cost list, and a separate file.
pub fn edit_items_file(data_dir: &Path) -> PathBuf {
    data_dir.join("edit-items.json")
}

/// Project folders whose Claude sessions started by the app get the session guard rules.
pub fn session_guard_file(data_dir: &Path) -> PathBuf {
    data_dir.join("session-guard.json")
}

/// Turn the session guard on or off for one project folder.
pub fn set_session_guard(data_dir: &Path, project: &str, on: bool) -> Result<(), String> {
    // Writing over a list that cannot be read would turn the guard off for the other projects.
    read_session_guards(data_dir)?;
    set_file(data_dir, &session_guard_file(data_dir), project, on)
}

/// Whether the session guard is on for `project`. An error when the list is there and cannot be read: unlike the
/// other switches, "off" is the unsafe answer for this one.
pub fn session_guard_enabled(data_dir: &Path, project: &Path) -> Result<bool, String> {
    Ok(listed(&read_session_guards(data_dir)?, project))
}

fn read_session_guards(data_dir: &Path) -> Result<Vec<String>, String> {
    let why = "The session guard's list of projects cannot be read (session-guard.json)";
    match fs::read_to_string(session_guard_file(data_dir)) {
        Ok(text) => serde_json::from_str(&text).map_err(|_| why.into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(_) => Err(why.into()),
    }
}

fn load_file(file: &Path) -> Vec<String> {
    fs::read_to_string(file)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn set_file(data_dir: &Path, file: &Path, project: &str, on: bool) -> Result<(), String> {
    if project.trim().is_empty() || project.chars().any(|c| c.is_control()) {
        return Err("not a project folder".into());
    }
    let mut list: Vec<String> = load_file(file)
        .into_iter()
        .filter(|p| p != project)
        .collect();
    if on {
        list.push(project.to_string());
    }
    if list.is_empty() {
        let _ = fs::remove_file(file);
        return Ok(());
    }
    fs::create_dir_all(data_dir).map_err(|e| e.to_string())?;
    fs::write(
        file,
        serde_json::to_string_pretty(&list).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}

fn listed(list: &[String], project: &Path) -> bool {
    list.iter().any(|p| same(Path::new(p), project))
}

/// Project folders whose cost figures may be returned by the MCP server and CLI.
pub fn load(data_dir: &Path) -> Vec<String> {
    load_file(&exposure_file(data_dir))
}

/// Turn the setting on or off for one project folder.
pub fn set(data_dir: &Path, project: &str, on: bool) -> Result<(), String> {
    set_file(data_dir, &exposure_file(data_dir), project, on)
}

/// Project folders where cleanup is turned on.
pub fn load_cleanup(data_dir: &Path) -> Vec<String> {
    load_file(&cleanup_file(data_dir))
}

/// Turn guarded cleanup on or off for one project folder.
pub fn set_cleanup(data_dir: &Path, project: &str, on: bool) -> Result<(), String> {
    set_file(data_dir, &cleanup_file(data_dir), project, on)
}

/// True only when cleanup is on for `project`. Any doubt is false.
pub fn cleanup_enabled(data_dir: Option<&Path>, project: &Path) -> bool {
    data_dir.is_some_and(|d| listed(&load_cleanup(d), project))
}

/// Project folders where private item text may be shared.
pub fn load_share(data_dir: &Path) -> Vec<String> {
    load_file(&share_file(data_dir))
}

/// Turn "share private items" on or off for one project folder.
pub fn set_share(data_dir: &Path, project: &str, on: bool) -> Result<(), String> {
    set_file(data_dir, &share_file(data_dir), project, on)
}

/// True only when sharing private items is on for `project`. Any doubt is false.
pub fn share_enabled(data_dir: Option<&Path>, project: &Path) -> bool {
    data_dir.is_some_and(|d| listed(&load_share(d), project))
}

/// Turn "Edit items" on or off for one project folder.
pub fn set_edit_items(data_dir: &Path, project: &str, on: bool) -> Result<(), String> {
    set_file(data_dir, &edit_items_file(data_dir), project, on)
}

/// True only when "Edit items" is on for `project`. Any doubt is false.
pub fn edit_items_enabled(data_dir: Option<&Path>, project: &Path) -> bool {
    data_dir.is_some_and(|d| listed(&load_file(&edit_items_file(d)), project))
}

/// Both are there and are the same folder.
pub(crate) fn same(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

/// True only when `project` is on the list. Any doubt (no data folder, no list, a path that cannot be resolved) is false.
pub fn enabled(data_dir: Option<&Path>, project: &Path) -> bool {
    data_dir.is_some_and(|d| listed(&load(d), project))
}

/// The nearest folder at or above `file` that has a `.git`, the project a ledger file belongs to.
pub fn project_root_of(file: &Path) -> Option<PathBuf> {
    let abs = fs::canonicalize(file).ok()?;
    abs.ancestors()
        .skip(1)
        .find(|d| d.join(".git").exists())
        .map(Path::to_path_buf)
}

/// Remove the list. Returns how many projects it held.
pub fn clear(data_dir: &Path) -> usize {
    let n = load(data_dir).len();
    let _ = fs::remove_file(exposure_file(data_dir));
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_data_folder_override_is_ignored_unless_allowed() {
        let env = |k: &str| match k {
            "PROJECT_EXPLORER_DATA" => Some("/tmp/fake".to_string()),
            "HOME" => Some("/home/u".to_string()),
            "APPDATA" => Some("C:/Users/u/AppData/Roaming".to_string()),
            _ => None,
        };
        assert_eq!(data_dir_from(true, &env), Some(PathBuf::from("/tmp/fake")));
        let real = data_dir_from(false, &env).unwrap();
        assert!(
            real.ends_with(APP_IDENTIFIER) && !real.starts_with("/tmp/fake"),
            "{}",
            real.display()
        );
        // an empty override still means "no folder" where it is allowed, and is ignored where it is not
        let empty = |k: &str| {
            if k == "PROJECT_EXPLORER_DATA" {
                Some(String::new())
            } else {
                env(k)
            }
        };
        assert_eq!(data_dir_from(true, &empty), None);
        assert_eq!(data_dir_from(false, &empty), Some(real));
    }

    fn project(t: &Path, name: &str) -> PathBuf {
        let p = t.join(name);
        fs::create_dir_all(p.join(".git")).unwrap();
        p
    }

    #[test]
    fn off_unless_the_project_is_listed_and_fails_closed() {
        let t = tempfile::tempdir().unwrap();
        let (data, a, b) = (
            t.path().join("data"),
            project(t.path(), "a"),
            project(t.path(), "b"),
        );
        assert!(!enabled(Some(&data), &a), "no file");
        assert!(!enabled(None, &a), "no data folder");
        set(&data, a.to_str().unwrap(), true).unwrap();
        assert!(enabled(Some(&data), &a));
        assert!(!enabled(Some(&data), &b), "per project");
        fs::write(exposure_file(&data), "{not json").unwrap();
        assert!(!enabled(Some(&data), &a), "a malformed file means nobody");
        fs::write(exposure_file(&data), "\"all\"").unwrap();
        assert!(!enabled(Some(&data), &a), "the wrong shape means nobody");
    }

    #[test]
    fn matches_the_same_folder_by_its_real_path_and_a_gone_folder_never_matches() {
        let t = tempfile::tempdir().unwrap();
        let data = t.path().join("data");
        let a = project(t.path(), "a");
        set(&data, a.to_str().unwrap(), true).unwrap();
        let roundabout = a.join("..").join("a");
        assert!(enabled(Some(&data), &roundabout));
        fs::remove_dir_all(&a).unwrap();
        assert!(!enabled(Some(&data), &a));
    }

    #[test]
    fn set_off_removes_and_clear_reports() {
        let t = tempfile::tempdir().unwrap();
        let data = t.path().join("data");
        set(&data, "/x", true).unwrap();
        set(&data, "/y", true).unwrap();
        set(&data, "/x", false).unwrap();
        assert_eq!(load(&data), vec!["/y".to_string()]);
        assert_eq!(clear(&data), 1);
        assert_eq!(clear(&data), 0);
        assert!(set(&data, "", true).is_err());
        assert!(!exposure_file(&data).exists());
    }

    #[test]
    fn cleanup_is_its_own_per_project_list_and_fails_closed() {
        let t = tempfile::tempdir().unwrap();
        let (data, a, b) = (
            t.path().join("data"),
            project(t.path(), "a"),
            project(t.path(), "b"),
        );
        assert!(!cleanup_enabled(Some(&data), &a), "off by default");
        assert!(!cleanup_enabled(None, &a));
        set_cleanup(&data, a.to_str().unwrap(), true).unwrap();
        assert!(cleanup_enabled(Some(&data), &a));
        assert!(!cleanup_enabled(Some(&data), &b), "per project");
        assert!(
            !enabled(Some(&data), &a),
            "cost exposure is a separate setting"
        );
        fs::write(cleanup_file(&data), "{not json").unwrap();
        assert!(
            !cleanup_enabled(Some(&data), &a),
            "a malformed file means nobody"
        );
        set_cleanup(&data, a.to_str().unwrap(), true).unwrap();
        set_cleanup(&data, a.to_str().unwrap(), false).unwrap();
        assert!(!cleanup_enabled(Some(&data), &a));
        assert!(set_cleanup(&data, "", true).is_err());
    }

    #[test]
    fn sharing_private_items_is_its_own_per_project_list_and_fails_closed() {
        let t = tempfile::tempdir().unwrap();
        let (data, a, b) = (
            t.path().join("data"),
            project(t.path(), "a"),
            project(t.path(), "b"),
        );
        assert!(!share_enabled(Some(&data), &a), "off by default");
        assert!(!share_enabled(None, &a));
        set_share(&data, a.to_str().unwrap(), true).unwrap();
        assert!(share_enabled(Some(&data), &a));
        assert!(!share_enabled(Some(&data), &b), "per project");
        assert!(
            !enabled(Some(&data), &a) && !cleanup_enabled(Some(&data), &a),
            "the other switches are separate"
        );
        fs::write(share_file(&data), "{not json").unwrap();
        assert!(
            !share_enabled(Some(&data), &a),
            "a malformed file means nobody"
        );
        fs::write(share_file(&data), "\"all\"").unwrap();
        assert!(
            !share_enabled(Some(&data), &a),
            "the wrong shape means nobody"
        );
        fs::write(share_file(&data), "[]").unwrap();
        set_share(&data, a.to_str().unwrap(), true).unwrap();
        set_share(&data, a.to_str().unwrap(), false).unwrap();
        assert!(!share_enabled(Some(&data), &a));
        assert!(set_share(&data, "", true).is_err());
    }

    #[test]
    fn editing_items_is_its_own_per_project_list_and_fails_closed() {
        let t = tempfile::tempdir().unwrap();
        let (data, a, b) = (
            t.path().join("data"),
            project(t.path(), "a"),
            project(t.path(), "b"),
        );
        assert!(!edit_items_enabled(Some(&data), &a), "off by default");
        assert!(!edit_items_enabled(None, &a));
        set_edit_items(&data, a.to_str().unwrap(), true).unwrap();
        assert!(edit_items_enabled(Some(&data), &a));
        assert!(!edit_items_enabled(Some(&data), &b), "per project");
        assert!(!cleanup_enabled(Some(&data), &a) && !share_enabled(Some(&data), &a));
        fs::write(edit_items_file(&data), "{not json").unwrap();
        assert!(!edit_items_enabled(Some(&data), &a));
    }

    #[test]
    fn finds_the_project_a_ledger_belongs_to() {
        let t = tempfile::tempdir().unwrap();
        let a = project(t.path(), "a");
        fs::create_dir_all(a.join("build-log")).unwrap();
        fs::write(a.join("build-log/X_RUN.md"), "x").unwrap();
        assert_eq!(
            project_root_of(&a.join("build-log/X_RUN.md")).unwrap(),
            fs::canonicalize(&a).unwrap()
        );
        let loose = t.path().join("loose.md");
        fs::write(&loose, "x").unwrap();
        assert!(project_root_of(&loose).is_none());
    }
}
