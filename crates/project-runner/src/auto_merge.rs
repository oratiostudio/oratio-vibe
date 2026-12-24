//! Whether GitHub's auto-merge may be on for a job's pull request (`docs/specs/lead-runner.md` sections 4.3
//! and 7, phase C7). The runner itself never merges. Off unless the owner names the repository under
//! `auto_merge` in the settings. Everything here reads; anything that cannot be read or is not certain
//! means no.
//!
//! The change check works on file names and diff lines, so it is deliberately strict but not proof: a
//! test can be weakened by lines that only add. The independent review check and code owner review are
//! the barrier for that.

use crate::github::GitHub;
use crate::preflight::{json, Clearance, PAGE, REVIEW_PATHS};
use crate::settings::AutoMerge;
use project_core::pull_view::file_flags;
use serde_json::Value;

/// GitHub Actions, whose checks come from workflows that run the repository's own files.
pub(crate) const ACTIONS_APP: i64 = 15368;
/// The most pages of changed files that are read; more means no.
const MAX_FILE_PAGES: usize = 10;

/// Whether the default branch is protected well enough: code owner review with no gap, approvals dropped
/// on a new push, and the owner's review check required, bound to an app that reports nothing else that is
/// required.
pub fn repository(clearance: &Clearance, branch: &str, choice: &AutoMerge) -> Result<(), String> {
    if clearance.default_branch() != branch {
        return Err("the default branch changed".into());
    }
    // There, asking queues a ready pull request, and turning auto-merge off cannot take it out again.
    if clearance.merge_queue() {
        return Err("the default branch merges through a queue".into());
    }
    if let Some(gap) = clearance.review_gaps().first() {
        return Err(gap.to_string());
    }
    if !clearance.stale_approvals_dismissed() {
        return Err("no ruleset dismisses approvals when new commits are pushed".into());
    }
    if choice.review_app == ACTIONS_APP {
        return Err("the review check cannot come from GitHub Actions".into());
    }
    let required = clearance.required();
    let review = required
        .iter()
        .any(|(c, a)| *c == choice.review_check && *a == Some(choice.review_app));
    if !review {
        return Err("the review check is not a required check of its app".into());
    }
    let shared = required
        .iter()
        .any(|(c, a)| *c != choice.review_check && *a == Some(choice.review_app));
    if shared {
        return Err("the review check's app also reports another required check".into());
    }
    Ok(())
}

/// Files that decide what a build or a check does, beyond those the pull request view flags.
fn guarded(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    let name = p.rsplit('/').next().unwrap_or_default();
    REVIEW_PATHS.iter().any(|r| {
        let r = r.to_ascii_lowercase();
        match r.strip_suffix('/') {
            Some(folder) => p.split('/').any(|part| part == folder),
            None => name == r,
        }
    }) || matches!(
        name,
        "codeowners"
            | ".gitattributes"
            | ".gitmodules"
            | "claude.local.md"
            | "agents.override.md"
            | ".npmrc"
            | "package-lock.json"
            | "npm-shrinkwrap.json"
            | "yarn.lock"
            | "pnpm-lock.yaml"
            | "cargo.lock"
            | "go.mod"
            | "go.sum"
            | "deny.toml"
            | "dockerfile"
            | "bun.lock"
            | "bun.lockb"
            | "uv.lock"
            | "poetry.lock"
            | "pipfile"
            | "pipfile.lock"
            | "gemfile"
            | "gemfile.lock"
            | "composer.json"
            | "composer.lock"
            | "noxfile.py"
            | "cmakelists.txt"
            | "rakefile"
            | "gradlew"
            | "gradle.properties"
            | "taskfile.yml"
            | "nextest.toml"
            | ".clippy.toml"
            | "rustfmt.toml"
            | ".rustfmt.toml"
            | ".yarnrc.yml"
            | ".pnpmfile.cjs"
            | "pnpm-workspace.yaml"
            | ".cursorrules"
            | ".windsurfrules"
            | "gemini.md"
            | "biome.json"
            | "biome.jsonc"
            | "ruff.toml"
            | ".ruff.toml"
            | ".flake8"
            | "mypy.ini"
            | ".mypy.ini"
            | "pylintrc"
            | ".pylintrc"
            | ".coveragerc"
            | "pyrightconfig.json"
            | "deno.json"
            | "deno.jsonc"
            | "turbo.json"
            | "turbo.jsonc"
            | "nx.json"
            | "go.work"
            | "go.work.sum"
            | ".editorconfig"
            | ".prettierignore"
            | ".eslintignore"
            | "lefthook.yml"
            | ".pre-commit-config.yml"
    ) || (name.starts_with("tauri.") && name.contains(".conf."))
        || (name.starts_with("requirements") && name.ends_with(".txt"))
        || name.starts_with(".mocharc")
        || name.ends_with(".bat")
        || name.ends_with(".cmd")
        || name.starts_with("playwright.config.")
        || name.starts_with("babel.config.")
        || name.ends_with(".ps1")
        || name.ends_with(".gradle")
        || name.ends_with(".mk")
        || name.ends_with(".gradle.kts")
        || name.starts_with(".golangci.")
        || name.starts_with("vitest.workspace.")
        || name.starts_with("vitest.setup.")
        || name.starts_with(".prettierrc")
        || name.starts_with("prettier.config.")
        || name.starts_with(".stylelintrc")
        || name.starts_with("stylelint.config.")
}

/// Whether an added line of a test file turns a test off or runs only some. The pull request view knows the
/// plain forms; this one also takes chains such as `test.describe.skip`, in every folder that holds tests.
fn turns_off(line: &str) -> bool {
    let call = line.split(['(', '`', ' ']).next().unwrap_or_default();
    let mut words = call.split('.');
    let test = matches!(words.next(), Some("it" | "test" | "describe" | "suite"));
    (test
        && words.any(|w| {
            matches!(
                w,
                "skip" | "only" | "fixme" | "todo" | "skipIf" | "runIf" | "fail" | "fails"
            )
        }))
        || ["xit(", "xtest(", "xdescribe(", "fit(", "fdescribe("]
            .iter()
            .any(|s| line.starts_with(s))
        || line.starts_with("pytest.skip(")
}

/// Whether a diff takes away something a test relies on, or could turn one off.
fn weakens(patch: &str, in_test_file: bool) -> bool {
    patch.lines().any(|line| {
        // A submodule moved to other code, none of which is in this diff.
        if line
            .get(1..)
            .is_some_and(|l| l.starts_with("Subproject commit "))
        {
            return true;
        }
        if let Some(removed) = line.strip_prefix('-') {
            let removed = removed.trim_start();
            // In a test file any removed line counts. Elsewhere, what looks like part of a test.
            in_test_file
                || removed.contains("assert")
                || removed.contains("expect(")
                || removed.starts_with("#[test")
                || removed.starts_with("#[tokio::test")
                || removed.starts_with("#[cfg(test")
                || removed.starts_with("mod test")
                || removed.starts_with("def test_")
                || removed.starts_with("func Test")
                || removed.starts_with("@Test")
        } else if let Some(added) = line.strip_prefix('+') {
            let added = added.trim_start();
            // Code that is no longer compiled is not tested. A test module's own line is left alone.
            (added.starts_with("#[cfg") && !added.starts_with("#[cfg(test)]"))
                || added.starts_with("#![cfg")
                || (in_test_file && turns_off(added))
        } else {
            false
        }
    })
}

/// Whether the path is one that holds tests.
fn holds_tests(path: &str) -> bool {
    let stem = path.rsplit('/').next().unwrap_or_default();
    let stem = stem.split('.').next().unwrap_or_default();
    let p = path.to_ascii_lowercase();
    let name = p.rsplit('/').next().unwrap_or_default();
    p.split('/')
        .rev()
        .skip(1)
        .any(|d| matches!(d, "test" | "tests" | "__tests__" | "spec" | "specs" | "e2e"))
        || name
            .split(['.', '_', '-'])
            .any(|w| matches!(w, "test" | "tests" | "spec"))
        || stem.ends_with("Test")
        || stem.ends_with("Tests")
}

fn file_refused(file: &Value) -> Option<&'static str> {
    let path = file["filename"].as_str().filter(|p| !p.is_empty());
    let Some(path) = path else {
        return Some("a changed file has no name");
    };
    let before = file["previous_filename"].as_str().unwrap_or(path);
    if guarded(path) || guarded(before) {
        return Some("it edits build, check or instruction files");
    }
    let tests = holds_tests(path) || holds_tests(before);
    match file["status"].as_str() {
        Some("added" | "modified") => {}
        Some("removed" | "renamed") if !tests => {}
        _ => return Some("it removes or moves a test file"),
    }
    let patch = file["patch"].as_str();
    if patch.is_some_and(|p| weakens(p, tests)) {
        return Some("it may remove or skip a test");
    }
    None
}

/// Whether the pull request's changes leave what checks it alone. Reads every changed file.
pub fn change(gh: &dyn GitHub, repo: &str, number: u32) -> Result<(), String> {
    const WHAT: &str = "the changed files";
    let read = |url: &str| json(gh, url, WHAT).map_err(|e| e.to_string());
    let expected = read(&format!("repos/{repo}/pulls/{number}"))?["changed_files"]
        .as_u64()
        .ok_or("the number of changed files is not known")?;
    let mut seen = 0;
    for page in 1..=MAX_FILE_PAGES {
        let url = format!("repos/{repo}/pulls/{number}/files?per_page={PAGE}&page={page}");
        let Value::Array(files) = read(&url)? else {
            return Err("the changed files are not understood".into());
        };
        let mut flags = Vec::new();
        if file_flags(&files, &mut flags) > 0 {
            return Err("a changed file has no diff to read".into());
        }
        if let Some(flag) = flags.first() {
            return Err(match flag.kind {
                "check-file" => "it edits build or check files".into(),
                _ => "it removes or skips a test".into(),
            });
        }
        if let Some(why) = files.iter().find_map(file_refused) {
            return Err(why.into());
        }
        seen += files.len() as u64;
        if files.len() < PAGE {
            // GitHub lists only so many; a short list must not read as a clean one.
            return if seen > 0 && seen == expected {
                Ok(())
            } else {
                Err("not every changed file was listed".into())
            };
        }
    }
    Err("too many changed files to check".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::github::Reply;
    use serde_json::json as body;

    struct Files(Value, u64);

    impl GitHub for Files {
        fn get(&self, endpoint: &str) -> Reply {
            Reply::Ok(if endpoint.contains("/files?") {
                self.0.to_string()
            } else {
                body!({ "changed_files": self.1 }).to_string()
            })
        }
        fn raw(&self, _: &str) -> Reply {
            Reply::Unreadable
        }
    }

    fn one(path: &str, status: &str, patch: &str) -> Result<(), String> {
        let files = body!([{ "filename": path, "status": status, "patch": patch }]);
        change(&Files(files, 1), "o/a", 7)
    }

    #[test]
    fn an_ordinary_change_passes() {
        assert_eq!(
            one("src/a.rs", "modified", "@@\n-let a = 1;\n+let a = 2;"),
            Ok(())
        );
        let tests = "@@\n+#[cfg(test)]\n+mod tests {\n+#[test]\n+fn a() {}\n+}";
        assert_eq!(one("src/a.rs", "added", tests), Ok(()));
        assert_eq!(one("src/old.rs", "removed", "@@\n-fn a() {}"), Ok(()));
    }

    #[test]
    fn build_check_and_instruction_files_keep_it_off() {
        for path in [
            ".github/workflows/ci.yml",
            ".github/CODEOWNERS",
            "package.json",
            "package-lock.json",
            "Cargo.lock",
            "crates/a/build.rs",
            "scripts/check.py",
            "AGENTS.md",
            "sub/CLAUDE.md",
            "prompts/dev-lead.md",
            ".claude/settings.json",
            ".mcp.json",
            "src-tauri/tauri.conf.json",
            ".config/nextest.toml",
            "requirements-dev.txt",
            "bun.lock",
            "run.cmd",
            "biome.json",
            "web/biome.jsonc",
            "ruff.toml",
            ".golangci.yml",
            ".golangci.toml",
            ".flake8",
            "mypy.ini",
            "vitest.workspace.ts",
            "settings.gradle.kts",
            "CLAUDE.local.md",
            "sub/AGENTS.override.md",
            "deno.json",
            "turbo.json",
            "go.work",
            ".prettierrc.json",
        ] {
            assert!(one(path, "modified", "@@\n+x").is_err(), "{path}");
        }
    }

    #[test]
    fn removed_and_skipped_tests_keep_it_off() {
        for (path, status, patch) in [
            ("tests/a.rs", "removed", "@@\n-x"),
            ("src/a_tests.rs", "modified", "@@\n-    check(1);"),
            ("src/a.test.ts", "modified", "@@\n-  const n = 1;"),
            (
                "src/a.rs",
                "modified",
                "@@\n-    assert_eq!(a, 1);\n+    let _ = a;",
            ),
            (
                "src/a.rs",
                "modified",
                "@@\n-#[test]\n-fn a() {}\n+#[test]\n+fn b() {}",
            ),
            ("src/a.rs", "modified", "@@\n+#[cfg(any())]"),
            ("src/a.rs", "modified", "@@\n-mod tests;"),
            ("src/FooTest.java", "modified", "@@\n-  run();"),
            ("e2e/a.ts", "modified", "@@\n-  run();"),
            (
                "vendor/lib",
                "modified",
                "@@\n-Subproject commit a\n+Subproject commit b",
            ),
            ("src/a.rs", "modified", "@@\n+#[ignore]"),
            ("src/a.test.ts", "modified", "@@\n+it.skip('x', f);"),
            (
                "src/a.test.ts",
                "modified",
                "@@\n+test.describe.skip('x', f);",
            ),
            ("src/a.spec.ts", "modified", "@@\n+  test.fixme();"),
            ("e2e/a.ts", "modified", "@@\n+test.only('x', f);"),
            ("specs/a.js", "modified", "@@\n+fdescribe('x', f);"),
        ] {
            assert!(one(path, status, patch).is_err(), "{path} {patch}");
        }
    }

    #[test]
    fn what_cannot_all_be_read_keeps_it_off() {
        let file = body!({ "filename": "src/a.rs", "status": "modified", "patch": "@@\n+x" });
        // Fewer listed than changed, none at all, no diff, no name, an unknown status.
        assert!(change(&Files(body!([file]), 2), "o/a", 7).is_err());
        assert!(change(&Files(body!([]), 0), "o/a", 7).is_err());
        assert!(change(&Files(body!({}), 1), "o/a", 7).is_err());
        let no_diff = body!([{ "filename": "a.png", "status": "modified" }]);
        assert!(change(&Files(no_diff, 1), "o/a", 7).is_err());
        assert!(one("src/a.rs", "copied", "@@\n+x").is_err());
        let nameless = body!([{ "status": "modified", "patch": "@@\n+x" }]);
        assert!(change(&Files(nameless, 1), "o/a", 7).is_err());
        let full: Vec<Value> = (0..PAGE).map(|_| file.clone()).collect();
        let why = change(&Files(Value::Array(full), 5000), "o/a", 7).unwrap_err();
        assert!(why.contains("too many"), "{why}");
    }
}
