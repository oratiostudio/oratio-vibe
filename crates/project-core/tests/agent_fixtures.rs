//! Guards the public agent fingerprint fixtures: they may hold only allow-listed fields and values,
//! so nothing from a private repository can slip in with a later edit.

use regex::Regex;
use serde_json::{Map, Value};
use std::{collections::BTreeSet, fs, path::PathBuf};

const FILES: &[&str] = &[
    "bot", "claude", "codex", "copilot", "cursor", "devin", "human",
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
    "Claude Sonnet 5.5",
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
    let id = Regex::new(&format!("^{name}(-[a-z]+)+$")).unwrap();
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
        let case_id = get("case")?
            .as_str()
            .filter(|s| id.is_match(s))
            .ok_or(format!("{name}: bad case id"))?;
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

/// Text-level check, applied to the README too: no links, no other addresses, no SHA-like strings.
fn check_text(text: &str) -> Result<(), String> {
    let mut rest = text.to_string();
    for email in EMAILS {
        rest = rest.replace(email, "");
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
        .collect();
    assert_eq!(found, expected);

    let readme = fs::read_to_string(dir().join("README.md")).unwrap();
    check_text(&readme).expect("README.md");

    let mut all = BTreeSet::new();
    for name in FILES {
        let text = fs::read_to_string(dir().join(format!("{name}.json"))).unwrap();
        check_text(&text).unwrap_or_else(|e| panic!("{name}.json {e}"));
        let value: Value = serde_json::from_str(&text).unwrap();
        for id in check_fixture(name, &value).unwrap() {
            assert!(readme.contains(&format!("`{id}`")), "{id} not in README");
            assert!(all.insert(id), "duplicate case id");
        }
    }
}

#[test]
fn guard_rejects_leaks() {
    let case = |signals: Value| {
        serde_json::json!({"agent": "human", "cases": [{
            "case": "human-x", "kind": "commit", "role": "none", "synthetic": false, "signals": signals
        }]})
    };
    assert!(check_fixture("human", &case(serde_json::json!({}))).is_ok());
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
    ] {
        assert!(check_text(bad).is_err(), "{bad}");
    }
}
