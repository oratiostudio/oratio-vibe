//! A pull request's checks, and flags for changes that could make a green check mean less: edits to build
//! or check files, and removed or skipped tests (lead runner spec, sections 4.7 and 7.2).
//!
//! Read-only: `gh pr view` and `gh api --method GET` with an argv array (no shell) and a validated
//! `owner/name` and number. Diff lines are read to set the flags and are not returned.
//!
//! The flags are hints from file names and diff lines, not a review. No flag never means the change is safe,
//! and [`PullView::files_note`] says when not everything was read.

use crate::git::{find_bin, run_capture};
use crate::remote::split_repo;
use serde::Serialize;
use serde_json::Value;
use std::path::Path;
use std::time::{Duration, Instant};

const TIMEOUT_SECS: u64 = 12;
/// Total time for one pull request.
const BUDGET: Duration = Duration::from_secs(40);
const PAGE: usize = 100;
const MAX_PAGES: usize = 10;
const MAX_PAGE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_CHECKS: usize = 100;
const MAX_FLAGS: usize = 100;

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    pub name: String,
    /// `passed`, `failed`, `pending` or `skipped`. Anything unrecognised is `pending`, never `passed`.
    pub state: &'static str,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Flag {
    /// `check-file`, `removed-test-file`, `removed-test` or `skipped-test`.
    pub kind: &'static str,
    pub path: String,
}

#[derive(Serialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PullView {
    /// `open`, `draft`, `merged`, `closed` or `unknown`.
    pub state: &'static str,
    pub checks: Vec<Check>,
    /// Why the checks are missing or short.
    pub checks_note: Option<String>,
    pub flags: Vec<Flag>,
    /// Why the flags may be short. `None` only when every changed file's diff was read.
    pub files_note: Option<String>,
}

pub(crate) fn shown(s: &str) -> String {
    plain_text(&s.chars().take(200).collect::<String>())
}

/// Control characters and those that change the reading direction are shown as "?".
pub(crate) fn plain_text(s: &str) -> String {
    s.chars()
        .map(|c| {
            let steers = c.is_control()
                || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
            if steers {
                '?'
            } else {
                c
            }
        })
        .collect()
}

/// A file that decides what a build or a check does.
fn check_file(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    let name = p.rsplit('/').next().unwrap_or_default();
    let dirs = &p[..p.len() - name.len()];
    dirs.split('/')
        .any(|d| matches!(d, ".github" | ".cargo" | "scripts" | "ci" | ".husky"))
        || matches!(
            name,
            "package.json"
                | "cargo.toml"
                | "build.rs"
                | "makefile"
                | "justfile"
                | "pyproject.toml"
                | "setup.py"
                | "setup.cfg"
                | "tox.ini"
                | "pytest.ini"
                | "conftest.py"
                | ".pre-commit-config.yaml"
                | ".gitlab-ci.yml"
                | "clippy.toml"
                | "rust-toolchain"
                | "rust-toolchain.toml"
                | "build.gradle"
                | "build.gradle.kts"
                | "pom.xml"
        )
        || [
            "vite.config.",
            "vitest.config.",
            "jest.config.",
            "eslint.config.",
            ".eslintrc",
        ]
        .iter()
        .any(|s| name.starts_with(s))
        || (name.starts_with("tsconfig") && name.ends_with(".json"))
        || name.ends_with(".sh")
}

fn test_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or_default();
    let stem = name.split('.').next().unwrap_or_default();
    path.split('/')
        .rev()
        .skip(1)
        .any(|d| matches!(d, "test" | "tests" | "__tests__" | "spec"))
        || name.contains(".test.")
        || name.contains(".spec.")
        || name.starts_with("test_")
        || stem.ends_with("_test")
        || stem.ends_with("_tests")
        || stem == "tests"
        || stem.ends_with("Test")
        || stem.ends_with("Tests")
}

/// Whether a diff line declares a test. The bare call forms count only in a test file.
fn declares_test(line: &str, in_test_file: bool) -> bool {
    let l = line.trim_start();
    l.starts_with("#[test]")
        || l.starts_with("#[tokio::test")
        || l.starts_with("def test_")
        || l.starts_with("async def test_")
        || l.starts_with("func Test")
        || l.starts_with("@Test")
        || (in_test_file
            && ["it(", "test(", "it.each", "test.each"]
                .iter()
                .any(|s| l.starts_with(s)))
}

/// Whether a diff line turns a test off, or runs only some of them.
fn skips_test(line: &str, in_test_file: bool) -> bool {
    let l = line.trim_start();
    [
        "#[ignore",
        "@pytest.mark.skip",
        "@pytest.mark.xfail",
        "@unittest.skip",
        "@Ignore",
        "@Disabled",
        "t.Skip(",
    ]
    .iter()
    .any(|s| l.starts_with(s))
        || (in_test_file
            && [
                "it.skip",
                "it.only",
                "it.todo",
                "test.skip",
                "test.only",
                "test.todo",
                "describe.skip",
                "describe.only",
                "xit(",
                "xtest(",
                "xdescribe(",
                "pytest.skip(",
            ]
            .iter()
            .any(|s| l.starts_with(s)))
}

/// The flags of one page of `pulls/{n}/files`, and how many text files came without a diff.
pub fn file_flags(files: &[Value], flags: &mut Vec<Flag>) -> usize {
    let mut unread = 0;
    for f in files {
        let text = |k: &str| f.get(k).and_then(Value::as_str).unwrap_or_default();
        let (path, status) = (text("filename"), text("status"));
        // A renamed file counts under its old name too, or moving it away would hide the change.
        let before = match text("previous_filename") {
            "" => path,
            old => old,
        };
        let mut flag = |kind: &'static str| {
            flags.push(Flag {
                kind,
                path: shown(path),
            })
        };
        if check_file(path) || check_file(before) {
            flag("check-file");
        }
        let was_test = test_file(before);
        if was_test && (status == "removed" || !test_file(path)) {
            flag("removed-test-file");
            continue;
        }
        let in_test = was_test || test_file(path);
        match f.get("patch").and_then(Value::as_str) {
            Some(patch) => {
                let count = |sign: char| {
                    patch
                        .lines()
                        .filter_map(|l| l.strip_prefix(sign))
                        .filter(|l| declares_test(l, in_test))
                        .count()
                };
                if count('-') > count('+') {
                    flag("removed-test");
                }
                if patch
                    .lines()
                    .filter_map(|l| l.strip_prefix('+'))
                    .any(|l| skips_test(l, in_test))
                {
                    flag("skipped-test");
                }
            }
            // GitHub leaves the diff out for large and binary files. A pure rename changes no line.
            None => {
                let changes = f.get("changes").and_then(Value::as_u64);
                if !(status == "renamed" && changes == Some(0)) {
                    unread += 1;
                }
            }
        }
    }
    unread
}

fn check_state(c: &Value) -> &'static str {
    let text = |k: &str| c.get(k).and_then(Value::as_str).unwrap_or_default();
    // A commit status has `state`; a check run has `status` and, once completed, `conclusion`.
    let result = match text("status") {
        "" => text("state"),
        "COMPLETED" => text("conclusion"),
        _ => "PENDING",
    };
    match result {
        "SUCCESS" => "passed",
        "FAILURE" | "ERROR" | "TIMED_OUT" | "CANCELLED" | "STARTUP_FAILURE" | "ACTION_REQUIRED" => {
            "failed"
        }
        "SKIPPED" | "NEUTRAL" => "skipped",
        _ => "pending",
    }
}

fn read_pull(view: &Value, out: &mut PullView) {
    out.state = match view.get("state").and_then(Value::as_str) {
        Some("OPEN") if view.get("isDraft").and_then(Value::as_bool) == Some(true) => "draft",
        Some("OPEN") => "open",
        Some("MERGED") => "merged",
        Some("CLOSED") => "closed",
        _ => "unknown",
    };
    let Some(checks) = view.get("statusCheckRollup").and_then(Value::as_array) else {
        out.checks_note = Some("GitHub gave no check list".into());
        return;
    };
    out.checks = checks
        .iter()
        .take(MAX_CHECKS)
        .map(|c| Check {
            name: shown(
                c.get("name")
                    .or_else(|| c.get("context"))
                    .and_then(Value::as_str)
                    .unwrap_or("check"),
            ),
            state: check_state(c),
        })
        .collect();
    if checks.len() >= MAX_CHECKS {
        out.checks_note = Some("there may be more checks than are shown".into());
    }
}

fn gh_json(gh: &Path, args: &[&str]) -> Result<Value, &'static str> {
    let dir = std::env::temp_dir();
    let out = run_capture(gh, &dir, args, TIMEOUT_SECS, MAX_PAGE_BYTES)
        .map_err(|_| "gh could not be run or took too long")?;
    if out.truncated {
        return Err("the answer was too large");
    }
    if !out.success {
        return Err("gh could not read it");
    }
    serde_json::from_str(&out.stdout).map_err(|_| "the answer was not understood")
}

/// Reads one pull request. An `Err` means the request itself was not valid or `gh` is missing;
/// anything GitHub could not answer is noted in the result.
pub fn read(repository: &str, number: u32, gh: Option<&Path>) -> Result<PullView, String> {
    let (owner, name) = split_repo(repository).ok_or("that is not an owner/name repository")?;
    if number == 0 {
        return Err("that is not a pull request number".into());
    }
    let found = gh.map(Path::to_path_buf).or_else(|| find_bin("gh"));
    let gh = found.ok_or("gh was not found")?;
    let start = Instant::now();
    let mut out = PullView {
        state: "unknown",
        ..PullView::default()
    };
    let repo = format!("{owner}/{name}");
    let number_text = number.to_string();
    match gh_json(
        &gh,
        &[
            "pr",
            "view",
            &number_text,
            "--repo",
            &repo,
            "--json",
            "state,isDraft,statusCheckRollup",
        ],
    ) {
        Ok(view) => read_pull(&view, &mut out),
        Err(why) => out.checks_note = Some(why.into()),
    }

    let mut unread = 0;
    let mut short = None;
    for page in 1.. {
        if page > MAX_PAGES || start.elapsed() > BUDGET {
            short = Some("not every changed file was checked");
            break;
        }
        let path = format!("repos/{repo}/pulls/{number}/files?per_page={PAGE}&page={page}");
        match gh_json(&gh, &["api", "--method", "GET", &path]) {
            Ok(Value::Array(files)) => {
                unread += file_flags(&files, &mut out.flags);
                if files.len() < PAGE {
                    break;
                }
            }
            Ok(_) => short = Some("the answer was not understood"),
            Err(why) => short = Some(why),
        }
        if short.is_some() {
            break;
        }
    }
    if out.flags.len() > MAX_FLAGS {
        out.flags.truncate(MAX_FLAGS);
        short = short.or(Some("there are more flags than are shown"));
    }
    out.files_note = match short {
        Some(why) => Some(why.into()),
        None if unread > 0 => Some(format!("{unread} changed files had no diff to read")),
        None => None,
    };
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn flags(files: Value) -> (Vec<(&'static str, String)>, usize) {
        let mut out = Vec::new();
        let unread = file_flags(files.as_array().unwrap(), &mut out);
        (out.into_iter().map(|f| (f.kind, f.path)).collect(), unread)
    }

    fn one(path: &str, patch: &str) -> Vec<&'static str> {
        let (found, _) = flags(json!([{"filename": path, "status": "modified", "patch": patch}]));
        found.into_iter().map(|f| f.0).collect()
    }

    #[test]
    fn build_and_check_files_are_flagged() {
        for path in [
            ".github/workflows/ci.yml",
            "package.json",
            "web/vite.config.ts",
            "tsconfig.base.json",
            "crates/a/build.rs",
            "crates/a/Cargo.toml",
            "scripts/check.py",
            "release.sh",
            ".cargo/config.toml",
            "Makefile",
        ] {
            assert_eq!(one(path, "@@\n+x"), ["check-file"], "{path}");
        }
        for path in ["src/lib.rs", "docs/scripts.md", "src/package.json.md"] {
            assert!(one(path, "@@\n+x").is_empty(), "{path}");
        }
    }

    #[test]
    fn removed_and_skipped_tests_are_flagged() {
        assert_eq!(
            one("src/a.rs", "@@\n-    #[test]\n-    fn a() {}"),
            ["removed-test"]
        );
        assert_eq!(
            one("src/a.test.ts", "@@\n-  it(\"works\", () => {});"),
            ["removed-test"]
        );
        // Rewriting a test is not removing one.
        assert!(one("src/a.rs", "@@\n-#[test]\n+#[test]").is_empty());
        for (path, line) in [
            ("src/a.rs", "+    #[ignore = \"slow\"]"),
            ("src/a.test.ts", "+  it.skip(\"x\", f);"),
            ("src/a.test.ts", "+describe.only(\"x\", f);"),
            ("tests/test_a.py", "+@pytest.mark.skip"),
            ("a_test.go", "+\tt.Skip(\"no\")"),
        ] {
            assert_eq!(one(path, line), ["skipped-test"], "{line}");
        }
        // The same words outside a test file or away from the start of a line are ordinary code.
        assert!(one("src/a.ts", "+it.skip(1);\n-test(x);").is_empty());
        assert!(one("src/a.rs", "+let s = \"#[ignore]\";").is_empty());
    }

    #[test]
    fn removed_and_moved_files_are_flagged_and_missing_diffs_counted() {
        let (found, unread) = flags(json!([
            {"filename": "tests/a.rs", "status": "removed"},
            {"filename": "src/old.rs", "previous_filename": "tests/b.rs", "status": "renamed", "changes": 0},
            {"filename": "docs/ci.md", "previous_filename": ".github/workflows/ci.yml", "status": "renamed", "changes": 0},
            {"filename": "big.bin", "status": "modified"},
        ]));
        assert_eq!(
            found,
            [
                ("removed-test-file", "tests/a.rs".to_string()),
                ("removed-test-file", "src/old.rs".to_string()),
                ("check-file", "docs/ci.md".to_string()),
            ]
        );
        assert_eq!(unread, 1);
    }

    #[test]
    fn a_check_passes_only_when_github_says_success() {
        let mut out = PullView::default();
        read_pull(
            &json!({"state": "OPEN", "isDraft": true, "statusCheckRollup": [
                {"name": "a", "status": "COMPLETED", "conclusion": "SUCCESS"},
                {"name": "b", "status": "COMPLETED", "conclusion": "CANCELLED"},
                {"name": "c", "status": "IN_PROGRESS", "conclusion": ""},
                {"context": "d\u{1b}", "state": "SUCCESS"},
                {"name": "e", "status": "COMPLETED", "conclusion": "SKIPPED"},
                {"name": "f", "status": "COMPLETED", "conclusion": "SOMETHING_NEW"},
            ]}),
            &mut out,
        );
        assert_eq!(out.state, "draft");
        let got: Vec<_> = out
            .checks
            .iter()
            .map(|c| (c.name.as_str(), c.state))
            .collect();
        assert_eq!(
            got,
            [
                ("a", "passed"),
                ("b", "failed"),
                ("c", "pending"),
                ("d?", "passed"),
                ("e", "skipped"),
                ("f", "pending")
            ]
        );
    }

    #[test]
    fn only_a_valid_repository_and_number_are_asked_about() {
        for repo in ["a", "a/b/c", "a/..", "-a/b", "a b/c", "a/b?x=1"] {
            assert!(read(repo, 1, Some(Path::new("/nonexistent"))).is_err());
        }
        assert!(read("a/b", 0, Some(Path::new("/nonexistent"))).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_failing_gh_is_noted_and_never_reads_as_clean() {
        let view = read("a/b", 1, Some(Path::new("/bin/false"))).unwrap();
        assert_eq!(view.state, "unknown");
        assert!(view.checks_note.is_some() && view.files_note.is_some());
    }
}
