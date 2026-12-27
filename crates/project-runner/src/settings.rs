//! `runner.json` in the app's data folder. The owner writes it by hand; nothing in this crate creates or
//! changes it. The app's Settings page changes only its `limits`, on the owner's click. Every problem with it means "off".
//!
//! ```json
//! { "enabled": true, "repositories": ["owner/name"] }
//! ```
//!
//! `limits` (optional) are the per-job limits (see [`crate::limits`]):
//! `"limits": { "tokens": 2000000, "usd": 10, "turns": 100, "minutes": 60 }`
//!
//! `repositories` is the allow-list. `acknowledged` (optional) names workflow jobs whose exposure the
//! owner accepts, per listed repository (see [`crate::preflight`]):
//! `"acknowledged": { "owner/name": ["ci.yml:audit"] }`
//!
//! Also optional, per listed repository (see [`crate::merge_loop`]):
//! - `"pull_request_checks": { "owner/name": ["e2e"] }` names required checks that never run on the default
//!   branch. They are judged on the merged pull request's last head instead.
//! - `"reviewers": { "owner/name": "login" }` lets that account's review comments start a further agent turn.
//!   Off without it. A token of that same account could post such comments, so leave it off for one. Anyone with
//!   write access to the repository can edit them too.
//! - `"auto_merge": { "owner/name": { "review_check": "security review", "review_app": 123 } }` lets the runner
//!   turn on GitHub's auto-merge there (see [`crate::auto_merge`]). Off without it. `review_check` and
//!   `review_app` name the required check of the independent reviewer and the app that alone reports it.
//!   `"method"` is `"squash"` (the default), `"merge"` or `"rebase"`.
//!
//! `run` (optional) is what `project-runner run` needs from the owner (see [`crate::run`]). Without it, or without
//! `not_contained`, nothing is started:
//! `"run": { "commit_name": "Runner", "commit_email": "you@example.com", "not_contained": true, "model": "sonnet",
//! "turn_minutes": 30 }`. The name and email are written into each commit. `not_contained` says that the owner accepts that no operating
//! system sandbox holds the agent. `model` and `turn_minutes`, the longest one agent turn may take, can be left out.

use crate::adapter::is_model;
use crate::limits::{Limits, RawLimits, MAX_MINUTES};
use crate::store::is_unsafe_to_show;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

const MAX_BYTES: u64 = 64 * 1024;
const MAX_REPOSITORIES: usize = 100;
/// The longest workflow file name or job id, in bytes.
pub(crate) const MAX_NAME: usize = 255;

pub fn settings_file(data_dir: &Path) -> PathBuf {
    data_dir.join("runner.json")
}

/// How the pull request is merged once GitHub's requirements are met.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MergeMethod {
    #[default]
    Squash,
    Merge,
    Rebase,
}

/// The owner's choice to let the runner turn on auto-merge for one repository.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AutoMerge {
    pub review_check: String,
    pub review_app: i64,
    #[serde(default)]
    pub method: MergeMethod,
}

/// What the owner chose for the agents that `project-runner run` starts.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Run {
    pub commit_name: String,
    pub commit_email: String,
    /// The owner accepts that jobs are not contained.
    #[serde(default)]
    pub not_contained: bool,
    pub model: Option<String>,
    pub turn_minutes: Option<u64>,
}

impl Run {
    fn is_valid(&self) -> bool {
        // They go into git settings and a commit's `Name <email>`.
        let plain = |s: &str, max: usize| {
            !s.is_empty()
                && s.len() <= max
                && s.trim() == s
                && !s.contains(['<', '>'])
                && !s.chars().any(is_unsafe_to_show)
        };
        let email = plain(&self.commit_email, 254)
            && !self.commit_email.contains(char::is_whitespace)
            && self
                .commit_email
                .split_once('@')
                .is_some_and(|(who, host)| {
                    !who.is_empty() && !host.is_empty() && !host.contains('@')
                });
        email
            && plain(&self.commit_name, 100)
            && self.model.as_deref().is_none_or(is_model)
            && self
                .turn_minutes
                .is_none_or(|m| (1..=MAX_MINUTES).contains(&m))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    enabled: bool,
    #[serde(default)]
    repositories: Vec<String>,
    #[serde(default)]
    acknowledged: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pull_request_checks: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    reviewers: BTreeMap<String, String>,
    #[serde(default)]
    auto_merge: BTreeMap<String, AutoMerge>,
    #[serde(default)]
    limits: RawLimits,
    run: Option<Run>,
}

/// Proof that the settings file turned the runner on. Only [`load`] makes one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Enabled {
    repositories: BTreeSet<String>,
    /// `(repository, "file.yml:job")`.
    acknowledged: BTreeSet<(String, String)>,
    pull_request_checks: BTreeSet<(String, String)>,
    reviewers: BTreeMap<String, String>,
    auto_merge: BTreeMap<String, AutoMerge>,
    limits: Limits,
    run: Option<Run>,
}

impl Enabled {
    /// What the owner chose for `project-runner run`, if anything.
    pub fn run(&self) -> Option<&Run> {
        self.run.as_ref()
    }

    pub fn repositories(&self) -> impl Iterator<Item = &str> {
        self.repositories.iter().map(String::as_str)
    }

    /// The limits of each job.
    pub fn limits(&self) -> Limits {
        self.limits
    }

    /// `repository` must already be in the form [`repository`] returns.
    pub fn allows(&self, repository: &str) -> bool {
        self.repositories.contains(repository)
    }

    /// Whether this required check only runs on pull requests.
    pub fn pull_request_check(&self, repository: &str, check: &str) -> bool {
        self.pull_request_checks
            .contains(&(repository.to_string(), check.to_string()))
    }

    /// The account whose review comments start a further turn, if the owner named one.
    pub fn reviewer(&self, repository: &str) -> Option<&str> {
        self.reviewers.get(repository).map(String::as_str)
    }

    /// Set only when the owner turned auto-merge on for this repository.
    pub fn auto_merge(&self, repository: &str) -> Option<&AutoMerge> {
        self.auto_merge.get(repository)
    }

    /// Whether the owner accepted what the job `file.yml:job` of this repository exposes.
    pub fn acknowledged(&self, repository: &str, job: &str) -> bool {
        self.acknowledged
            .contains(&(repository.to_string(), job.to_string()))
    }
}

/// Why the runner is off. The messages never quote the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Off {
    Missing,
    Unreadable,
    Malformed,
    Disabled,
}

impl std::fmt::Display for Off {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Off::Missing => "there is no settings file",
            Off::Unreadable => "the settings file cannot be read",
            Off::Malformed => "the settings file is not valid",
            Off::Disabled => "the settings file says it is off",
        })
    }
}

/// A repository as `owner/name`, lower-cased so two spellings cannot hold two run locks.
pub fn repository(s: &str) -> Option<String> {
    let (owner, name) = s.split_once('/')?;
    let owner_ok = !owner.is_empty()
        && owner.len() <= 39
        && owner
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-');
    let name_ok = !matches!(name, "" | "." | "..")
        && name.len() <= 100
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
    (owner_ok && name_ok).then(|| s.to_ascii_lowercase())
}

/// `file.yml:job`. No wildcard: each job is named. A file name may hold spaces and the like.
fn acknowledged_job(s: &str) -> bool {
    s.split_once(':').is_some_and(|(file, job)| {
        let file_ok = file.len() <= MAX_NAME
            && (file.ends_with(".yml") || file.ends_with(".yaml"))
            && !file.contains(['/', '\\', '*'])
            && !file.chars().any(is_unsafe_to_show);
        let job_ok = !job.is_empty()
            && job.len() <= MAX_NAME
            && job
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
        file_ok && job_ok
    })
}

pub fn load(data_dir: &Path) -> Result<Enabled, Off> {
    let path = settings_file(data_dir);
    let meta = fs::metadata(&path).map_err(|e| {
        if e.kind() == ErrorKind::NotFound {
            Off::Missing
        } else {
            Off::Unreadable
        }
    })?;
    // A pipe or a device could block or never end.
    if !meta.is_file() {
        return Err(Off::Unreadable);
    }
    let mut text = String::new();
    fs::File::open(&path)
        .and_then(|f| f.take(MAX_BYTES + 1).read_to_string(&mut text))
        .map_err(|_| Off::Unreadable)?;
    if text.len() as u64 > MAX_BYTES {
        return Err(Off::Malformed);
    }
    // Windows editors may add a byte order mark.
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    // serde also reads a struct from an array, so `[true]` would turn the runner on.
    if !text.trim_start().starts_with('{') {
        return Err(Off::Malformed);
    }
    let raw: Raw = serde_json::from_str(text).map_err(|_| Off::Malformed)?;
    // As above: serde would also read the limits from an array.
    let value: serde_json::Value = serde_json::from_str(text).map_err(|_| Off::Malformed)?;
    if ["limits", "run"]
        .iter()
        .any(|k| value.get(k).is_some_and(|v| !v.is_object()))
        || raw.run.as_ref().is_some_and(|r| !r.is_valid())
    {
        return Err(Off::Malformed);
    }
    let lists = value.get("auto_merge").and_then(|a| a.as_object());
    if lists.is_some_and(|a| a.values().any(|v| !v.is_object())) {
        return Err(Off::Malformed);
    }
    let limits = raw.limits.checked().ok_or(Off::Malformed)?;
    if raw.repositories.len() > MAX_REPOSITORIES {
        return Err(Off::Malformed);
    }
    // One bad entry rejects the whole file: a typo must not leave a partly understood allow-list.
    let repositories = raw
        .repositories
        .iter()
        .map(|r| repository(r))
        .collect::<Option<BTreeSet<_>>>()
        .ok_or(Off::Malformed)?;
    // Only for listed repositories, so a misspelt one is noticed.
    let mut acknowledged = BTreeSet::new();
    for (name, jobs) in raw.acknowledged {
        let name = repository(&name)
            .filter(|n| repositories.contains(n))
            .ok_or(Off::Malformed)?;
        for job in jobs {
            if !acknowledged_job(&job) {
                return Err(Off::Malformed);
            }
            acknowledged.insert((name.clone(), job));
        }
    }
    let listed = |name: &str| {
        repository(name)
            .filter(|n| repositories.contains(n))
            .ok_or(Off::Malformed)
    };
    let mut pull_request_checks = BTreeSet::new();
    for (name, checks) in raw.pull_request_checks {
        let name = listed(&name)?;
        for check in checks {
            if check.is_empty() || check.len() > MAX_NAME || check.chars().any(is_unsafe_to_show) {
                return Err(Off::Malformed);
            }
            pull_request_checks.insert((name.clone(), check));
        }
    }
    let mut reviewers = BTreeMap::new();
    for (name, login) in raw.reviewers {
        let plain = !login.is_empty()
            && login.len() <= 39
            && login
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-');
        if !plain {
            return Err(Off::Malformed);
        }
        reviewers.insert(listed(&name)?, login);
    }
    let mut auto_merge = BTreeMap::new();
    for (name, choice) in raw.auto_merge {
        let check = &choice.review_check;
        if check.is_empty()
            || check.len() > MAX_NAME
            || check.chars().any(is_unsafe_to_show)
            || choice.review_app <= 0
            || auto_merge.insert(listed(&name)?, choice).is_some()
        {
            return Err(Off::Malformed);
        }
    }
    if !raw.enabled {
        return Err(Off::Disabled);
    }
    Ok(Enabled {
        repositories,
        acknowledged,
        pull_request_checks,
        reviewers,
        auto_merge,
        limits,
        run: raw.run,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load_text(text: &str) -> Result<Enabled, Off> {
        let d = tempfile::tempdir().unwrap();
        fs::write(settings_file(d.path()), text).unwrap();
        load(d.path())
    }

    #[test]
    fn auto_merge_is_off_unless_it_is_named_for_a_listed_repository() {
        let with = |more: &str| {
            load_text(&format!(
                r#"{{"enabled":true,"repositories":["O/A"]{more}}}"#
            ))
        };
        assert_eq!(with("").unwrap().auto_merge("o/a"), None);
        let on = with(r#","auto_merge":{"o/a":{"review_check":"review","review_app":9}}"#).unwrap();
        let choice = on.auto_merge("o/a").unwrap();
        assert_eq!(
            (
                choice.review_check.as_str(),
                choice.review_app,
                choice.method
            ),
            ("review", 9, MergeMethod::Squash)
        );
        for bad in [
            r#"{"o/b":{"review_check":"review","review_app":9}}"#,
            r#"{"o/a":{"review_check":"","review_app":9}}"#,
            r#"{"o/a":{"review_check":"review","review_app":0}}"#,
            r#"{"o/a":{"review_check":"review"}}"#,
            r#"{"o/a":{"review_check":"review","review_app":9,"method":"force"}}"#,
            r#"{"o/a":{"review_check":"review","review_app":9,"extra":1}}"#,
            r#"{"o/a":["review",9]}"#,
            r#"{"o/a":true}"#,
        ] {
            let text = format!(r#","auto_merge":{bad}"#);
            assert_eq!(with(&text), Err(Off::Malformed), "{bad}");
        }
    }

    #[test]
    fn off_without_a_file() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(load(d.path()), Err(Off::Missing));
        assert_eq!(load(&d.path().join("no-such-folder")), Err(Off::Missing));
    }

    #[test]
    fn off_when_malformed() {
        for text in [
            "",
            "{",
            "true",
            "[]",
            "[true]",
            r#"[true,["a/b"]]"#,
            r#"{"enabled":false,"enabled":true}"#,
            "{}",
            r#"{"enabled":"true"}"#,
            r#"{"enabled":1}"#,
            r#"{"enabled":true,"extra":1}"#,
            r#"{"enabled":true,"repositories":"a/b"}"#,
            r#"{"enabled":true,"repositories":["a/b","nope"]}"#,
            r#"{"enabled":true,"repositories":["a/.."]}"#,
            r#"{"enabled":true,"repositories":["a/b/c"]}"#,
        ] {
            assert_eq!(load_text(text), Err(Off::Malformed), "{text}");
        }
        let big = format!(r#"{{"enabled":true}}{}"#, " ".repeat(MAX_BYTES as usize));
        assert_eq!(load_text(&big), Err(Off::Malformed));
    }

    #[test]
    fn off_when_a_folder_is_in_the_way() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir(settings_file(d.path())).unwrap();
        assert_eq!(load(d.path()), Err(Off::Unreadable));
    }

    #[test]
    fn a_byte_order_mark_is_accepted() {
        assert!(load_text("\u{feff}{\"enabled\":true}").is_ok());
    }

    #[test]
    fn acknowledged_jobs_are_named_one_by_one() {
        let text = |ack: &str| {
            format!(r#"{{"enabled":true,"repositories":["O/a"],"acknowledged":{ack}}}"#)
        };
        let on = load_text(&text(r#"{"o/A":["ci.yml:audit"]}"#)).unwrap();
        assert!(on.acknowledged("o/a", "ci.yml:audit"));
        assert!(!on.acknowledged("o/a", "ci.yml:other"));
        assert!(load_text(&text(r#"{"o/a":["my ci (v2).yaml:audit"]}"#)).is_ok());
        for ack in [
            r#"{"o/b":["ci.yml:audit"]}"#,
            r#"{"o/a":["ci.yml"]}"#,
            r#"{"o/a":["ci.yml:*"]}"#,
            r#"{"o/a":["audit:ci.yml"]}"#,
            r#"["ci.yml:audit"]"#,
            r#"{"o/a":["a/ci.yml:audit"]}"#,
            r#"{"o/a":["ci.yml:au dit"]}"#,
            r#"{"o/a":["c\u001bi.yml:audit"]}"#,
        ] {
            assert_eq!(load_text(&text(ack)), Err(Off::Malformed), "{ack}");
        }
    }

    #[test]
    fn pull_request_checks_and_reviewers_are_for_listed_repositories() {
        let text = |more: &str| format!(r#"{{"enabled":true,"repositories":["O/a"],{more}}}"#);
        let on = load_text(&text(
            r#""pull_request_checks":{"o/A":["e2e (linux)"]},"reviewers":{"o/a":"Some-One"}"#,
        ))
        .unwrap();
        assert!(on.pull_request_check("o/a", "e2e (linux)"));
        assert!(!on.pull_request_check("o/a", "build"));
        assert_eq!(on.reviewer("o/a"), Some("Some-One"));
        assert_eq!(
            load_text(&text(r#""reviewers":{}"#))
                .unwrap()
                .reviewer("o/a"),
            None
        );
        for more in [
            r#""pull_request_checks":{"o/b":["e2e"]}"#,
            r#""pull_request_checks":{"o/a":[""]}"#,
            r#""reviewers":{"o/b":"x"}"#,
            r#""reviewers":{"o/a":"x y"}"#,
            r#""reviewers":{"o/a":["x"]}"#,
        ] {
            assert_eq!(load_text(&text(more)), Err(Off::Malformed), "{more}");
        }
    }

    #[test]
    fn limits_have_defaults_and_bad_ones_turn_the_runner_off() {
        let with = |l: &str| load_text(&format!(r#"{{"enabled":true,"limits":{l}}}"#));
        assert_eq!(
            load_text(r#"{"enabled":true}"#).unwrap().limits(),
            Limits::default()
        );
        let l = with(r#"{"usd":2.5,"turns":7}"#).unwrap().limits();
        assert_eq!((l.usd_micros, l.turns), (2_500_000, 7));
        assert_eq!(
            (l.tokens, l.minutes),
            (Limits::default().tokens, Limits::default().minutes)
        );
        for bad in [
            "[]",
            "[1,2,3,4]",
            "null",
            r#"{"tokens":0}"#,
            r#"{"turns":0}"#,
            r#"{"minutes":0}"#,
            r#"{"minutes":10081}"#,
            r#"{"usd":0}"#,
            r#"{"usd":0.001}"#,
            r#"{"usd":-1}"#,
            r#"{"usd":1e12}"#,
            r#"{"tokens":-1}"#,
            r#"{"tokens":1.5}"#,
            r#"{"tokens":"9"}"#,
            r#"{"token":9}"#,
            r#"{"turns":1,"turns":2}"#,
        ] {
            assert_eq!(with(bad), Err(Off::Malformed), "{bad}");
        }
    }

    #[test]
    fn disabled_and_enabled() {
        assert_eq!(
            load_text(r#"{"enabled":false,"repositories":["a/b"]}"#),
            Err(Off::Disabled)
        );
        let on = load_text(r#"{"enabled":true,"repositories":["Owner/Name.js"]}"#).unwrap();
        assert!(on.allows("owner/name.js"));
        assert!(!on.allows("owner/other"));
        assert_eq!(
            load_text(r#"{"enabled":true}"#)
                .unwrap()
                .repositories()
                .count(),
            0
        );
    }

    #[test]
    fn what_a_run_needs_is_read_strictly() {
        let run = |text: &str| {
            load_text(&format!(
                r#"{{"enabled":true,"repositories":["o/a"],"run":{text}}}"#
            ))
        };
        let given = |more: &str| {
            run(&format!(
                r#"{{"commit_name":"A B","commit_email":"a@b.c"{more}}}"#
            ))
        };
        let least = given("").unwrap();
        let r = least.run().unwrap();
        assert!(!r.not_contained && r.model.is_none() && r.turn_minutes.is_none());
        assert!(given(r#","model":"sonnet","turn_minutes":30,"not_contained":true"#).is_ok());
        for more in [
            r#","model":"--help""#,
            r#","model":"a b""#,
            r#","turn_minutes":0"#,
            r#","turn_minutes":99999999"#,
            r#","not_contained":"yes""#,
            r#","other":1"#,
        ] {
            assert_eq!(given(more), Err(Off::Malformed), "{more}");
        }
        for (name, email) in [
            ("", "a@b.c"),
            (" a", "a@b.c"),
            ("a<b", "a@b.c"),
            ("a\\nb", "a@b.c"),
            ("a", "a"),
            ("a", "@b"),
            ("a", "a@b@c"),
            ("a", "a @b.c"),
            ("a", "a@b.c>"),
        ] {
            let text = format!(r#"{{"commit_name":"{name}","commit_email":"{email}"}}"#);
            assert_eq!(run(&text), Err(Off::Malformed), "{text}");
        }
        for text in [r#"["a","a@b.c"]"#, "true", r#"{"commit_name":"a"}"#] {
            assert_eq!(run(text), Err(Off::Malformed), "{text}");
        }
    }
}
