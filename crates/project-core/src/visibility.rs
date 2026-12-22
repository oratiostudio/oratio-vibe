//! Whether a project's remote is private, so the app can warn before cost data is pushed somewhere public.
//! Read-only: one `git remote get-url` and, when allowed, one `gh repo view`.

use crate::git::{find_bin, run, run_timeout};
use std::path::Path;

/// `private` | `public` | `unknown` | `none` (no remote: nothing is pushed anywhere).
/// Anything that is not a confirmed private GitHub repository is `unknown` or `public`, never `private`.
pub fn remote_visibility(root: &Path, use_gh: bool) -> &'static str {
    let Ok(url) = run(root, &["remote", "get-url", "origin"]) else {
        return "none";
    };
    if url.trim().is_empty() {
        return "none";
    }
    if !use_gh || !url.contains("github.com") {
        return "unknown";
    }
    let Some(gh) = find_bin("gh") else {
        return "unknown";
    };
    match run_timeout(
        &gh,
        root,
        &["repo", "view", "--json", "isPrivate", "--jq", ".isPrivate"],
        12,
    ) {
        Ok(out) => parse_is_private(&out),
        Err(_) => "unknown",
    }
}

fn parse_is_private(out: &str) -> &'static str {
    match out.trim() {
        "true" => "private",
        "false" => "public",
        _ => "unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_clear_answer_is_trusted() {
        assert_eq!(parse_is_private("true\n"), "private");
        assert_eq!(parse_is_private("false"), "public");
        assert_eq!(parse_is_private(""), "unknown");
        assert_eq!(parse_is_private("null"), "unknown");
    }

    #[test]
    fn no_remote_and_non_github_remotes() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        let git = |a: &[&str]| {
            assert!(std::process::Command::new("git")
                .args(a)
                .current_dir(d)
                .output()
                .unwrap()
                .status
                .success())
        };
        git(&["init", "-q"]);
        assert_eq!(remote_visibility(d, true), "none");
        git(&["remote", "add", "origin", "https://example.invalid/x/y.git"]);
        assert_eq!(remote_visibility(d, true), "unknown");
        git(&[
            "remote",
            "set-url",
            "origin",
            "https://github.com/example/y.git",
        ]);
        assert_eq!(
            remote_visibility(d, false),
            "unknown",
            "gh is not asked when the owner turned it off"
        );
    }
}
