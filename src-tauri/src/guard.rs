//! Session guard rules for the Claude sessions the app starts (docs/specs/managed-program.md, 5.5): a settings file in
//! the app's data folder, passed with `claude --settings`. Off for every project until the owner turns it on. Nothing
//! is written into the project and the owner's own Claude settings are not touched.
//!
//! These are permission rules that match the text of a command. They stop the usual way of doing something, not every
//! way, and are no protection on GitHub.

use project_core::{exposure, git, launches};
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};

/// Files whose change is asked about first: CI, dependencies and tests.
const ASK_FILES: &[&str] = &[
    ".github/**",
    "**/.gitlab-ci.yml",
    "**/package.json",
    "**/package-lock.json",
    "**/Cargo.toml",
    "**/Cargo.lock",
    "**/pyproject.toml",
    "**/requirements*.txt",
    "**/go.mod",
    "**/go.sum",
    "**/yarn.lock",
    "**/pnpm-lock.yaml",
    "**/poetry.lock",
    "**/uv.lock",
    "**/Gemfile*",
    "**/pom.xml",
    "**/build.gradle*",
    ".circleci/**",
    "**/Jenkinsfile",
    "**/spec/**",
    "**/test_*.py",
    "**/tests/**",
    "**/test/**",
    "**/__tests__/**",
    "**/*.test.*",
    "**/*.spec.*",
    "**/*_test.*",
    "**/*_tests.*",
];

/// `main`, `master` and what `origin` calls its default branch, when that name is plain enough to put in a rule.
fn default_branches(dir: &Path) -> Vec<String> {
    let mut all = vec!["main".to_string(), "master".to_string()];
    let head = git::run(
        dir,
        &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"],
    );
    if let Some(name) = head
        .ok()
        .and_then(|h| h.trim().strip_prefix("origin/").map(str::to_string))
    {
        let plain = name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._/-".contains(&b));
        if !name.is_empty() && plain && !all.contains(&name) {
            all.push(name);
        }
    }
    all
}

/// The settings file for this project, exactly as it is shown and passed.
pub fn settings(dir: &Path) -> String {
    let mut deny = Vec::new();
    for b in default_branches(dir) {
        for push in ["git push", "git -C * push"] {
            for end in [
                format!(" * {b}"),
                format!(" * {b} *"),
                format!(" * +{b}"),
                format!(" * +{b} *"),
                format!(" *:{b}"),
                format!(" *:{b} *"),
                format!(" *refs/heads/{b}"),
                format!(" *refs/heads/{b} *"),
            ] {
                deny.push(format!("{push}{end}"));
            }
        }
    }
    deny.extend(["gh pr merge".into(), "gh pr merge *".into()]);
    // A push that names no branch may be a push of the default branch.
    let ask = [
        "git push",
        "git push origin",
        "git push *HEAD",
        "git push -f",
        "git push --force*",
        "git push * --force*",
        "git push *--all*",
        "git push *--mirror*",
        "git -C * push",
    ];
    // Claude Code on Windows also runs commands through PowerShell, which has rules of its own.
    let both = |rules: Vec<&str>| -> Vec<String> {
        ["Bash", "PowerShell"]
            .iter()
            .flat_map(|tool| rules.iter().map(move |r| format!("{tool}({r})")))
            .collect()
    };
    let deny = both(deny.iter().map(String::as_str).collect());
    let mut ask = both(ask.to_vec());
    ask.extend(ASK_FILES.iter().map(|f| format!("Edit({f})")));
    let value = json!({ "permissions": { "deny": deny, "ask": ask } });
    format!("{value:#}\n")
}

/// The main checkout of the repository `dir` is a worktree of, when it is one.
fn main_checkout(dir: &Path) -> Option<PathBuf> {
    let common = git::run(
        dir,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )
    .ok()?;
    let common = PathBuf::from(common.trim());
    (common.file_name()? == ".git").then(|| common.parent().map(Path::to_path_buf))?
}

/// Whether the guard is on for this folder or for the project it is a worktree of.
fn on(data_dir: &Path, dir: &Path) -> Result<bool, String> {
    Ok(exposure::session_guard_enabled(data_dir, dir)?
        || match main_checkout(dir) {
            Some(main) => exposure::session_guard_enabled(data_dir, &main)?,
            None => false,
        })
}

fn file(data_dir: &Path, dir: &Path) -> PathBuf {
    let name = launches::sha256(&dir.to_string_lossy());
    data_dir
        .join("session-guards")
        .join(format!("{}.json", &name[..16]))
}

/// The file to start a Claude session with: `None` when the guard is off. An error when it is on and the file cannot
/// be written, so that no session starts without the rules the owner asked for.
pub fn prepare(data_dir: Option<&Path>, dir: &Path) -> Result<Option<PathBuf>, String> {
    let Some(data) = data_dir else {
        return Ok(None);
    };
    if !on(data, dir)? {
        return Ok(None);
    }
    let path = file(data, dir);
    let why = |e: std::io::Error| format!("The session guard could not be written: {e}");
    fs::create_dir_all(data.join("session-guards")).map_err(why)?;
    // A link there would be written through.
    if fs::symlink_metadata(&path).is_ok_and(|m| !m.is_file()) {
        return Err("The session guard file is not a plain file, so nothing was started".into());
    }
    fs::write(&path, settings(dir)).map_err(why)?;
    Ok(Some(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("app");
        fs::create_dir_all(dir.join(".git")).unwrap();
        let data = t.path().join("data");
        (t, data, dir)
    }

    #[test]
    fn off_gives_no_file_and_on_writes_what_is_shown() {
        let (_t, data, dir) = project();
        assert_eq!(prepare(Some(&data), &dir), Ok(None));
        assert!(!data.join("session-guards").exists());
        exposure::set_session_guard(&data, dir.to_str().unwrap(), true).unwrap();
        let path = prepare(Some(&data), &dir).unwrap().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), settings(&dir));
        assert!(path.starts_with(&data) && !path.starts_with(&dir));
    }

    #[test]
    fn the_rules_name_the_default_branches_and_merging() {
        let (_t, _, dir) = project();
        let text = settings(&dir);
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        let has = |list: &str, rule: &str| {
            v["permissions"][list]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r == rule)
        };
        assert!(has("deny", "Bash(git push * main)"));
        assert!(has("deny", "Bash(git push *:master)"));
        assert!(has("deny", "Bash(gh pr merge *)"));
        assert!(has("deny", "Bash(git push * +main)"));
        assert!(has("deny", "PowerShell(git push * main)"));
        assert!(has("ask", "Bash(git push *HEAD)"));
        assert!(has("ask", "Edit(.github/**)"));
    }

    #[test]
    fn a_worktree_of_a_guarded_project_is_guarded() {
        let t = tempfile::tempdir().unwrap();
        let (data, dir, tree) = (
            t.path().join("data"),
            t.path().join("app"),
            t.path().join("tree"),
        );
        fs::create_dir(&dir).unwrap();
        let run = |args: &[&str]| {
            let ok = std::process::Command::new("git")
                .current_dir(&dir)
                .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
                .args(args)
                .output()
                .unwrap()
                .status
                .success();
            assert!(ok, "{args:?}");
        };
        run(&["init", "-q"]);
        run(&["commit", "-q", "--allow-empty", "-m", "one"]);
        run(&["worktree", "add", "-q", tree.to_str().unwrap()]);
        exposure::set_session_guard(&data, dir.to_str().unwrap(), true).unwrap();
        assert!(prepare(Some(&data), &tree).unwrap().is_some());
    }

    #[test]
    fn a_list_that_cannot_be_read_stops_the_start() {
        let (_t, data, dir) = project();
        fs::create_dir_all(&data).unwrap();
        fs::write(exposure::session_guard_file(&data), "[").unwrap();
        assert!(prepare(Some(&data), &dir).is_err());
        assert!(exposure::set_session_guard(&data, dir.to_str().unwrap(), true).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_in_its_place_stops_the_start() {
        let (t, data, dir) = project();
        exposure::set_session_guard(&data, dir.to_str().unwrap(), true).unwrap();
        fs::create_dir_all(data.join("session-guards")).unwrap();
        let other = t.path().join("other");
        fs::write(&other, "keep").unwrap();
        std::os::unix::fs::symlink(&other, file(&data, &dir)).unwrap();
        assert!(prepare(Some(&data), &dir).is_err());
        assert_eq!(fs::read_to_string(other).unwrap(), "keep");
    }
}
