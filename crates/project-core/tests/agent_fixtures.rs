//! Guards the public agent fingerprint fixtures. The JSON files may hold only allow-listed fields, values and
//! case ids, so a new one needs a deliberate edit here. The README is prose: it is only checked for links,
//! addresses, SHA-like strings and `owner/name` shapes, so names written as plain words still need review.

use regex::Regex;
use serde_json::{Map, Value};
use std::{collections::BTreeSet, fs, path::PathBuf};

const FILES: &[&str] = &[
    "bot", "claude", "codex", "copilot", "cursor", "devin", "human",
];
const CASE_IDS: &[&str] = &[
    "bot-dependabot-pr",
    "bot-dependabot-commit",
    "bot-dependabot-check",
    "bot-actions-check",
    "bot-code-scanning-review",
    "claude-commit-coauthor-trailer",
    "claude-commit-coauthor-lowercase-key",
    "claude-commit-coauthor-no-model",
    "claude-commit-coauthor-other-model",
    "claude-commit-vendor-account",
    "claude-commit-session-trailer",
    "claude-pr-footer-and-branch",
    "claude-pr-session-link",
    "claude-pr-via-app",
    "claude-pr-branch-prefix",
    "claude-branch-prefix",
    "codex-synthetic-branch-prefix",
    "codex-synthetic-review",
    "copilot-review",
    "copilot-review-comment",
    "copilot-swe-agent-review",
    "copilot-review-event",
    "copilot-agent-event",
    "copilot-commit-swe-agent-trailer",
    "copilot-commit-app-trailer",
    "copilot-commit-short-name-trailer",
    "copilot-commit-autofix-trailer",
    "copilot-pr-via-app",
    "copilot-synthetic-pr-bot-author",
    "copilot-synthetic-branch-prefix",
    "cursor-commit-agent-account",
    "cursor-commit-bot-author",
    "cursor-commit-trailer",
    "cursor-pr-via-app-and-branch",
    "cursor-pr-link",
    "cursor-issue-via-app",
    "devin-synthetic-branch-prefix",
    "devin-synthetic-pr-bot-author",
    "human-pr-feature-branch",
    "human-commit-plain",
    "human-commit-web-merge",
    "human-branch",
];
const KINDS: &[&str] = &[
    "branch",
    "check_run",
    "commit",
    "event",
    "issue",
    "pull_request",
    "review",
    "review_comment",
];
const ROLES: &[&str] = &["authored", "involved", "none"];
const LOGINS: &[&str] = &[
    "Copilot",
    "chatgpt-codex-connector[bot]",
    "claude",
    "copilot-pull-request-reviewer[bot]",
    "copilot-swe-agent[bot]",
    "cursor[bot]",
    "cursoragent",
    "dependabot[bot]",
    "devin-ai-integration[bot]",
    "github-advanced-security[bot]",
];
const APP_SLUGS: &[&str] = &[
    "claude",
    "copilot-pull-request-reviewer",
    "copilot-swe-agent",
    "cursor",
    "dependabot",
    "github-actions",
];
/// Public vendor noreply addresses; the only `@` strings allowed anywhere in the fixtures.
const EMAILS: &[&str] = &[
    "noreply@anthropic.com",
    "cursoragent@cursor.com",
    "noreply@github.com",
    "support@github.com",
    "175728472+Copilot@users.noreply.github.com",
    "198982749+Copilot@users.noreply.github.com",
    "223556219+Copilot@users.noreply.github.com",
    "49699333+dependabot[bot]@users.noreply.github.com",
];
const TRAILER_KEYS: &[&str] = &[
    "Claude-Session",
    "Co-Authored-By",
    "Co-authored-by",
    "Signed-off-by",
];
const TRAILER_NAMES: &[&str] = &[
    "Claude",
    "Claude Opus 5.5",
    "Claude Sonnet 5.5",
    "Copilot",
    "Copilot App",
    "Copilot Autofix powered by AI",
    "Cursor Agent",
    "copilot-swe-agent[bot]",
    "dependabot[bot]",
];
const BRANCHES: &[&str] = &[
    "claude/placeholder",
    "codex/placeholder",
    "copilot/placeholder",
    "cursor/placeholder",
    "dependabot/placeholder",
    "devin/placeholder",
    "docs/placeholder",
    "feature/placeholder",
];
const FLAGS: &[&str] = &[
    "has_cursor_link",
    "has_generated_footer",
    "has_session_link",
];

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/agents")
}

fn object<'a>(v: &'a Value, keys: &[&str], at: &str) -> Result<&'a Map<String, Value>, String> {
    let map = v.as_object().ok_or(format!("{at}: not an object"))?;
    match map.keys().find(|k| !keys.contains(&k.as_str())) {
        Some(k) => Err(format!("{at}: field `{k}` is not allowed")),
        None => Ok(map),
    }
}

fn one_of<'a>(v: &'a Value, allowed: &[&str], at: &str) -> Result<&'a str, String> {
    v.as_str()
        .filter(|s| allowed.contains(s))
        .ok_or(format!("{at}: value is not allowed"))
}

fn check_signals(v: &Value) -> Result<(), String> {
    let mut keys = vec![
        "app_slug",
        "author",
        "author_email",
        "branch",
        "check_app_slug",
        "committer",
        "committer_email",
        "event",
        "trailers",
    ];
    keys.extend(FLAGS);
    for (key, value) in object(v, &keys, "signals")? {
        match key.as_str() {
            "author" | "committer" => {
                let account = object(value, &["login", "type"], key)?;
                let kind = account.get("type").ok_or(format!("{key}: no type"))?;
                one_of(kind, &["Bot", "User"], key)?;
                if let Some(login) = account.get("login") {
                    one_of(login, LOGINS, key)?;
                }
            }
            "app_slug" | "check_app_slug" => {
                one_of(value, APP_SLUGS, key)?;
            }
            "author_email" | "committer_email" => {
                one_of(value, EMAILS, key)?;
            }
            "branch" => {
                one_of(value, BRANCHES, key)?;
            }
            "event" => {
                one_of(value, &["copilot_work_started"], key)?;
            }
            "trailers" => {
                for t in value.as_array().ok_or("trailers: not an array")? {
                    let t = object(t, &["email", "key", "name"], "trailer")?;
                    one_of(t.get("key").unwrap_or(&Value::Null), TRAILER_KEYS, "key")?;
                    if let Some(name) = t.get("name") {
                        one_of(name, TRAILER_NAMES, "trailer name")?;
                    }
                    if let Some(email) = t.get("email") {
                        one_of(email, EMAILS, "trailer email")?;
                    }
                }
            }
            _ => {
                if !value.is_boolean() {
                    return Err(format!("{key}: not a boolean"));
                }
            }
        }
    }
    Ok(())
}

/// Validates one fixture file and returns its case ids.
fn check_fixture(name: &str, v: &Value) -> Result<Vec<String>, String> {
    let file = object(v, &["agent", "cases"], name)?;
    if file.get("agent").and_then(Value::as_str) != Some(name) {
        return Err(format!("{name}: agent does not match the file name"));
    }
    let mut ids = Vec::new();
    for case in file
        .get("cases")
        .and_then(Value::as_array)
        .ok_or("no cases")?
    {
        let c = object(
            case,
            &["case", "kind", "role", "signals", "synthetic"],
            name,
        )?;
        let get = |k: &str| c.get(k).ok_or(format!("{name}: case without `{k}`"));
        let case_id = one_of(get("case")?, CASE_IDS, name)?;
        if !case_id.starts_with(&format!("{name}-")) {
            return Err(format!("{case_id}: case is in the wrong file"));
        }
        one_of(get("kind")?, KINDS, case_id)?;
        one_of(get("role")?, ROLES, case_id)?;
        let synthetic = get("synthetic")?
            .as_bool()
            .ok_or(format!("{case_id}: synthetic is not a boolean"))?;
        if synthetic != case_id.contains("-synthetic-") {
            return Err(format!("{case_id}: id and synthetic flag disagree"));
        }
        check_signals(get("signals")?).map_err(|e| format!("{case_id}: {e}"))?;
        ids.push(case_id.to_string());
    }
    Ok(ids)
}

/// Rejects repeated keys: `serde_json` keeps only the last one, so the others would go unvalidated.
fn parse(text: &str) -> Result<Value, String> {
    fn keys(v: &Value) -> usize {
        match v {
            Value::Object(m) => m.len() + m.values().map(keys).sum::<usize>(),
            Value::Array(a) => a.iter().map(keys).sum(),
            _ => 0,
        }
    }
    let value: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    // Matching whole strings keeps quotes and colons inside a value from counting as a key.
    let written = Regex::new(r#""(?:[^"\\]|\\.)*"(\s*:)?"#)
        .unwrap()
        .captures_iter(text)
        .filter(|c| c.get(1).is_some())
        .count();
    if written != keys(&value) {
        return Err("has a duplicate key".into());
    }
    Ok(value)
}

/// Text-level check, applied to the README too: no links, no other addresses, no SHA-like strings and
/// no `owner/name` shapes other than the placeholder branches and this test's path.
fn check_text(text: &str) -> Result<(), String> {
    let mut rest = text.to_string();
    for email in EMAILS {
        rest = rest.replace(email, "");
    }
    let repo_like = Regex::new(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+").unwrap();
    if repo_like
        .find_iter(&rest)
        .map(|m| m.as_str().trim_end_matches('.'))
        .any(|m| m != "tests/agent_fixtures.rs" && !BRANCHES.contains(&m))
    {
        return Err("contains an owner/name shape".into());
    }
    for (what, pattern) in [
        ("URL", r"(?i)://|\bwww\.|\b[a-z0-9-]+\.(com|ai|io|dev)/"),
        ("@ address", "[@\u{ff20}]"),
        ("hex string", r"[0-9a-fA-F]{7,}"),
    ] {
        if Regex::new(pattern).unwrap().is_match(&rest) {
            return Err(format!("contains a {what}"));
        }
    }
    Ok(())
}

#[test]
fn fixtures_hold_only_allow_listed_data() {
    let expected: BTreeSet<String> = FILES
        .iter()
        .map(|f| format!("{f}.json"))
        .chain(["README.md".to_string()])
        .collect();
    let found: BTreeSet<String> = fs::read_dir(dir())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        // Finder creates this on macOS; it is never committed.
        .filter(|f| f != ".DS_Store")
        .collect();
    assert_eq!(found, expected);

    let readme = fs::read_to_string(dir().join("README.md")).unwrap();
    check_text(&readme).expect("README.md");

    let mut all = BTreeSet::new();
    for name in FILES {
        let text = fs::read_to_string(dir().join(format!("{name}.json"))).unwrap();
        check_text(&text).unwrap_or_else(|e| panic!("{name}.json {e}"));
        let value = parse(&text).unwrap_or_else(|e| panic!("{name}.json {e}"));
        for id in check_fixture(name, &value).unwrap() {
            assert!(readme.contains(&format!("`{id}`")), "{id} not in README");
            assert!(all.insert(id), "duplicate case id");
        }
    }
}

#[test]
fn guard_rejects_leaks() {
    let named = |id: &str, signals: Value| {
        serde_json::json!({"agent": "human", "cases": [{
            "case": id, "kind": "commit", "role": "none", "synthetic": false, "signals": signals
        }]})
    };
    let case = |signals: Value| named("human-commit-plain", signals);
    assert!(check_fixture("human", &case(serde_json::json!({}))).is_ok());
    for id in ["human-private-name", "bot-actions-check"] {
        assert!(check_fixture("human", &named(id, serde_json::json!({}))).is_err());
    }
    assert!(parse(r#"{"a": "b\": c", "d": [{"a": 1}]}"#).is_ok());
    assert!(parse(r#"{"signals": {"title": "x"}, "signals": {}}"#).is_err());
    for bad in [
        serde_json::json!({"title": "secret"}),
        serde_json::json!({"author": {"type": "User", "login": "someone"}}),
        serde_json::json!({"branch": "feature/secret-name"}),
        serde_json::json!({"committer_email": "person@example.test"}),
        serde_json::json!({"trailers": [{"key": "Co-Authored-By", "name": "A Person"}]}),
    ] {
        assert!(check_fixture("human", &case(bad)).is_err());
    }
    for bad in [
        "see https://example.test",
        "example.com/path",
        "person@example.test",
        "commit 1a2b3c4",
        "seen in someone/private-repo.",
    ] {
        assert!(check_text(bad).is_err(), "{bad}");
    }
}
