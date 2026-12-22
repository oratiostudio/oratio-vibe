//! The check before any job (`docs/specs/lead-runner.md` sections 4.1 and 7, phase C6). It is meant to
//! run when a repository is enabled and again before each launch. Only GitHub GET queries; anything
//! that cannot be read counts as not protected.
//!
//! [`check`] refuses when the repository is not on the allow-list, there is no credential, the default
//! branch has no required checks, or a workflow would hand something to the pushed code that the owner
//! has not acknowledged. What only matters for auto-merge (the review path) is reported, not refused.

use crate::credentials::{CredentialStore, StoreError, Token};
use crate::github::{GitHub, Reply};
use crate::settings::{self, Enabled};
use crate::store::is_unsafe_to_show;
use crate::workflows::{self, Why};
use serde_json::Value;
use std::collections::BTreeSet;

const MAX_WORKFLOWS: usize = 50;
pub(crate) const PAGE: usize = 100;
/// The most pages of checks or statuses that are read; a required check beyond them refuses.
pub(crate) const MAX_PAGES: usize = 10;
/// The contents API lists at most this many entries of a folder and says nothing about the rest.
const MAX_LISTED: usize = 1000;
/// A check run that reached one of these ran. `skipped`, `cancelled` and unfinished ones did not.
const RAN: &[&str] = &["success", "failure", "neutral", "timed_out"];
/// GitHub's repository role id for admin, as ruleset bypass lists give it.
const ADMIN_ROLE: u64 = 5;

/// Paths whose changes need the owner's review (spec sections 7.1 and 7.2).
pub const REVIEW_PATHS: &[&str] = &[
    ".github/",
    "AGENTS.md",
    "CLAUDE.md",
    "prompts/",
    ".claude/",
    ".mcp.json",
    ".codex/",
    ".cursor/",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exposure {
    /// `file.yml:job`, the form the settings file's `acknowledged` list takes.
    pub job: String,
    pub why: Vec<Why>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    NotEnabled,
    NoCredential,
    Credential(StoreError),
    NoGh,
    /// Named by a fixed description, never by what GitHub answered.
    Unreadable(&'static str),
    /// A workflow file that cannot be read or understood, by its cleaned name.
    Workflow(String),
    NotProtected,
    NoRequiredChecks,
    NoCheckOnDefaultBranch,
    Exposed(Vec<Exposure>),
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refusal::NotEnabled => f.write_str("the repository is not enabled for the runner"),
            Refusal::NoCredential => {
                f.write_str("no token is stored (see `project-runner token set`)")
            }
            Refusal::Credential(e) => e.fmt(f),
            Refusal::NoGh => f.write_str("the gh program was not found"),
            Refusal::Unreadable(what) => {
                write!(f, "cannot read {what}, so it is not safe to start")
            }
            Refusal::Workflow(name) => write!(
                f,
                "cannot read the workflow file `{name}`, so it is not safe to start"
            ),
            Refusal::NotProtected => f.write_str("the default branch is not protected"),
            Refusal::NoRequiredChecks => f.write_str("the default branch requires no checks"),
            Refusal::NoCheckOnDefaultBranch => {
                f.write_str("no required check has run on the default branch's latest commit")
            }
            Refusal::Exposed(jobs) => {
                f.write_str("workflow jobs would expose something to the pushed code:")?;
                for j in jobs {
                    let why: Vec<String> = j.why.iter().map(Why::to_string).collect();
                    write!(f, "\n  {} ({})", j.job, why.join(", "))?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for Refusal {}

/// Why auto-merge must stay off. None of these stops a job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviewGap {
    NoCodeOwnerReview,
    /// A ruleset's bypass list is not shown to this token.
    BypassUnknown,
    Bypass,
    /// Or it cannot be told that it is not.
    IdentityIsAdmin,
    /// A required check that any app or status could satisfy.
    UnboundCheck(String),
    NoCodeOwners(&'static str),
    CodeOwnersUnreadable,
}

impl std::fmt::Display for ReviewGap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ReviewGap::NoCodeOwnerReview => f.write_str("no ruleset requires code owner review"),
            ReviewGap::BypassUnknown => f.write_str("a ruleset's bypass list cannot be read"),
            ReviewGap::Bypass => f.write_str("the runner's identity may be in a bypass list"),
            ReviewGap::IdentityIsAdmin => f.write_str("the token's identity may be an admin"),
            ReviewGap::UnboundCheck(c) => write!(
                f,
                "the required check `{}` is not bound to an app",
                shown(c)
            ),
            ReviewGap::NoCodeOwners(p) => write!(f, "CODEOWNERS does not cover {p}"),
            ReviewGap::CodeOwnersUnreadable => f.write_str("CODEOWNERS cannot be read"),
        }
    }
}

/// Names from GitHub reach the terminal and logs. The cap leaves room for the longest `file.yml:job`
/// the settings file takes, so a refused job can be copied into it whole.
fn shown(s: &str) -> String {
    s.chars()
        .take(2 * settings::MAX_NAME + 1)
        .map(|c| if is_unsafe_to_show(c) { '?' } else { c })
        .collect()
}

/// Proof that a repository passed the check just now. Only [`check`] makes one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clearance {
    repository: String,
    default_branch: String,
    required_checks: Vec<String>,
    required: Required,
    stale_approvals_dismissed: bool,
    merge_queue: bool,
    review_gaps: Vec<ReviewGap>,
}

impl Clearance {
    pub fn repository(&self) -> &str {
        &self.repository
    }
    pub fn default_branch(&self) -> &str {
        &self.default_branch
    }
    pub fn required_checks(&self) -> &[String] {
        &self.required_checks
    }
    /// Each required check with the app it is bound to.
    pub(crate) fn required(&self) -> &Required {
        &self.required
    }
    /// Whether a ruleset drops approvals when new commits are pushed; auto-merge needs that.
    pub(crate) fn stale_approvals_dismissed(&self) -> bool {
        self.stale_approvals_dismissed
    }
    /// Whether a ruleset merges through a queue; auto-merge cannot be withdrawn from one.
    pub(crate) fn merge_queue(&self) -> bool {
        self.merge_queue
    }
    /// Empty only when the review path is confirmed; auto-merge needs that.
    pub fn review_gaps(&self) -> &[ReviewGap] {
        &self.review_gaps
    }
}

pub(crate) fn json(gh: &dyn GitHub, endpoint: &str, what: &'static str) -> Result<Value, Refusal> {
    match gh.get(endpoint) {
        Reply::Ok(text) => serde_json::from_str(&text).map_err(|_| Refusal::Unreadable(what)),
        _ => Err(Refusal::Unreadable(what)),
    }
}

/// A branch name that can go into a request path unchanged.
pub(crate) fn plain_branch(b: &str) -> bool {
    !b.is_empty()
        && b.len() <= 200
        && !b.contains("..")
        && !b.starts_with(['/', '-', '.'])
        && !b.ends_with('/')
        && b.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.' | b'/'))
}

/// `text` as one segment of a request path. It also keeps `gh` from filling in `{placeholders}`.
pub(crate) fn segment(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// A workflow file name that can be asked for.
fn file_name(name: &str) -> bool {
    !name.starts_with('.')
        && name.len() <= settings::MAX_NAME
        && !name.contains(['/', '\\'])
        && !name.chars().any(is_unsafe_to_show)
}

/// Each required context, and the app it is bound to.
pub(crate) type Required = Vec<(String, Option<i64>)>;

struct Protection {
    required: Required,
    code_owner_review: bool,
    stale_approvals_dismissed: bool,
    merge_queue: bool,
    rulesets: BTreeSet<u64>,
}

fn require(list: &mut Required, context: &str, app: Option<i64>) {
    let app = app.filter(|a| *a > 0);
    match list.iter_mut().find(|(c, _)| c == context) {
        Some(entry) => entry.1 = entry.1.or(app),
        None => list.push((context.to_string(), app)),
    }
}

/// Rulesets (the active rules for the branch) and classic protection, as far as a reader may see them.
fn protection(gh: &dyn GitHub, repo: &str, branch: &str) -> Result<Protection, Refusal> {
    const RULES: &str = "the branch rules";
    const BRANCH: &str = "the branch protection";
    let url = format!("repos/{repo}/rules/branches/{branch}?per_page={PAGE}");
    let rules = json(gh, &url, RULES)?;
    let rules = rules
        .as_array()
        .filter(|r| r.len() < PAGE)
        .ok_or(Refusal::Unreadable(RULES))?;
    let info = json(gh, &format!("repos/{repo}/branches/{branch}"), BRANCH)?;
    let protected = info["protected"]
        .as_bool()
        .ok_or(Refusal::Unreadable(BRANCH))?;
    let mut found = Protection {
        required: Vec::new(),
        code_owner_review: false,
        stale_approvals_dismissed: false,
        merge_queue: false,
        rulesets: BTreeSet::new(),
    };
    for rule in rules {
        let kind = rule["type"].as_str().ok_or(Refusal::Unreadable(RULES))?;
        let parameters = &rule["parameters"];
        match kind {
            "required_status_checks" => {
                let checks = parameters["required_status_checks"]
                    .as_array()
                    .ok_or(Refusal::Unreadable(RULES))?;
                for c in checks {
                    let context = c["context"].as_str().ok_or(Refusal::Unreadable(RULES))?;
                    require(&mut found.required, context, c["integration_id"].as_i64());
                }
            }
            "pull_request" => {
                found.code_owner_review |=
                    parameters["require_code_owner_review"].as_bool() == Some(true);
                found.stale_approvals_dismissed |=
                    parameters["dismiss_stale_reviews_on_push"].as_bool() == Some(true);
            }
            "merge_queue" => found.merge_queue = true,
            _ => continue,
        }
        let id = rule["ruleset_id"].as_u64();
        found.rulesets.insert(id.ok_or(Refusal::Unreadable(RULES))?);
    }
    let classic = &info["protection"];
    let status = &classic["required_status_checks"];
    let enforced = protected
        && classic["enabled"].as_bool() != Some(false)
        && status["enforcement_level"]
            .as_str()
            .is_some_and(|l| l != "off");
    if enforced {
        for context in status["contexts"].as_array().into_iter().flatten() {
            let context = context.as_str().ok_or(Refusal::Unreadable(BRANCH))?;
            let app = status["checks"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|c| c["context"].as_str() == Some(context))
                .and_then(|c| c["app_id"].as_i64());
            require(&mut found.required, context, app);
        }
    }
    if rules.is_empty() && !protected {
        return Err(Refusal::NotProtected);
    }
    if found.required.is_empty() {
        return Err(Refusal::NoRequiredChecks);
    }
    Ok(found)
}

/// The default branch's required checks, each with the app it is bound to.
pub(crate) fn required(gh: &dyn GitHub, repo: &str, branch: &str) -> Result<Required, Refusal> {
    Ok(protection(gh, repo, branch)?.required)
}

/// Whether this check run is one of the required checks, and really ran.
fn check_run_counts(run: &Value, required: &Required) -> bool {
    run["conclusion"].as_str().is_some_and(|c| RAN.contains(&c))
        && required.iter().any(|(context, app)| {
            run["name"] == context.as_str()
                && app.is_none_or(|a| run["app"]["id"].as_i64() == Some(a))
        })
}

/// The same for a commit status. A status does not say which app sent it, so it cannot stand for a
/// check that is bound to one.
fn status_counts(status: &Value, required: &Required) -> bool {
    status["state"]
        .as_str()
        .is_some_and(|s| matches!(s, "success" | "failure" | "error"))
        && required
            .iter()
            .any(|(context, app)| app.is_none() && status["context"] == context.as_str())
}

/// Required checks that only run on pull requests can never turn the default branch green, so at
/// least one has to have run there.
fn runs_on_default_branch(
    gh: &dyn GitHub,
    repo: &str,
    branch: &str,
    required: &Required,
) -> Result<(), Refusal> {
    const WHAT: &str = "the default branch's checks";
    type Counts = fn(&Value, &Required) -> bool;
    let sources: [(&str, &str, Counts); 2] = [
        ("check-runs", "check_runs", check_run_counts),
        ("status", "statuses", status_counts),
    ];
    let mut unreadable = false;
    for (endpoint, list, counts) in sources {
        for page in 1..=MAX_PAGES {
            let url =
                format!("repos/{repo}/commits/{branch}/{endpoint}?per_page={PAGE}&page={page}");
            let body = json(gh, &url, WHAT).ok();
            let Some(entries) = body.as_ref().and_then(|b| b[list].as_array()) else {
                unreadable = true;
                break;
            };
            if entries.iter().any(|e| counts(e, required)) {
                return Ok(());
            }
            if entries.len() < PAGE {
                break;
            }
        }
    }
    // With a source unread, it cannot be said that nothing ran.
    Err(if unreadable {
        Refusal::Unreadable(WHAT)
    } else {
        Refusal::NoCheckOnDefaultBranch
    })
}

/// Whether a job using this environment waits for a person before it starts.
fn needs_approval(gh: &dyn GitHub, repo: &str, environment: &str) -> bool {
    // An expression names no one environment.
    if matches!(environment, "" | "." | "..")
        || environment.len() > settings::MAX_NAME
        || environment.contains("${{")
    {
        return false;
    }
    let url = format!("repos/{repo}/environments/{}", segment(environment));
    json(gh, &url, "an environment").is_ok_and(|e| {
        e["protection_rules"].as_array().is_some_and(|rules| {
            rules.iter().any(|r| {
                r["type"] == "required_reviewers"
                    && r["reviewers"].as_array().is_some_and(|v| !v.is_empty())
            })
        })
    })
}

/// Reads every workflow on the default branch and refuses unacknowledged exposure.
fn exposure(gh: &dyn GitHub, enabled: &Enabled, repo: &str, branch: &str) -> Result<(), Refusal> {
    const LIST: &str = "the workflow folder";
    let url = format!("repos/{repo}/contents/.github/workflows?ref={branch}");
    let listing = match gh.get(&url) {
        Reply::Ok(text) => serde_json::from_str::<Value>(&text).ok(),
        // No folder, but only if the token can list the repository's files at all.
        Reply::NotFound => {
            json(gh, &format!("repos/{repo}/contents?ref={branch}"), LIST)?;
            return Ok(());
        }
        Reply::Unreadable => None,
    };
    let entries = listing
        .as_ref()
        .and_then(Value::as_array)
        .filter(|e| e.len() < MAX_LISTED)
        .ok_or(Refusal::Unreadable(LIST))?;
    let mut files = Vec::new();
    for entry in entries {
        let name = entry["name"].as_str().ok_or(Refusal::Unreadable(LIST))?;
        if !(name.ends_with(".yml") || name.ends_with(".yaml")) {
            continue;
        }
        if entry["type"] != "file" || !file_name(name) {
            return Err(Refusal::Workflow(shown(name)));
        }
        files.push(name);
    }
    if files.len() > MAX_WORKFLOWS {
        return Err(Refusal::Unreadable(LIST));
    }
    // Reading this needs admin rights, so a narrow token usually cannot: then it is "not known".
    let url = format!("repos/{repo}/actions/permissions/workflow");
    let default_read_only = json(gh, &url, "the default token permission")
        .is_ok_and(|v| v["default_workflow_permissions"] == "read");
    let mut exposed = Vec::new();
    for name in files {
        let url = format!(
            "repos/{repo}/contents/.github/workflows/{}?ref={branch}",
            segment(name)
        );
        let unread = || Refusal::Workflow(shown(name));
        let Reply::Ok(text) = gh.raw(&url) else {
            return Err(unread());
        };
        let findings = workflows::analyse(&text, default_read_only).map_err(|_| unread())?;
        for f in findings {
            let job = format!("{name}:{}", f.job);
            let gated = || {
                f.environment
                    .as_deref()
                    .is_some_and(|e| needs_approval(gh, repo, e))
            };
            if !enabled.acknowledged(repo, &job) && !gated() {
                exposed.push(Exposure {
                    job: shown(&job),
                    why: f.why,
                });
            }
        }
    }
    if exposed.is_empty() {
        Ok(())
    } else {
        Err(Refusal::Exposed(exposed))
    }
}

/// Whether a line gives the whole folder or file an owner. A line without owners anywhere in the file
/// means "not sure".
fn covers(code_owners: &str, path: &str) -> bool {
    let mut covered = false;
    for line in code_owners.lines() {
        let line = line.split('#').next().unwrap_or("");
        let mut words = line.split_whitespace();
        let Some(pattern) = words.next() else {
            continue;
        };
        if words.next().is_none() {
            return false;
        }
        covered |= pattern == "*" || pattern.strip_prefix('/').unwrap_or(pattern) == path;
    }
    covered
}

fn review_gaps(
    gh: &dyn GitHub,
    repo: &str,
    branch: &str,
    found: &Protection,
    admin: Option<bool>,
) -> Vec<ReviewGap> {
    let mut gaps = Vec::new();
    if admin != Some(false) {
        gaps.push(ReviewGap::IdentityIsAdmin);
    }
    if !found.code_owner_review {
        gaps.push(ReviewGap::NoCodeOwnerReview);
    }
    for id in &found.rulesets {
        let ruleset = json(gh, &format!("repos/{repo}/rulesets/{id}"), "a ruleset").ok();
        let gap = match ruleset.as_ref().and_then(|r| r["bypass_actors"].as_array()) {
            None => Some(ReviewGap::BypassUnknown),
            // Admins may bypass as long as the runner is known not to be one.
            Some(actors) => actors
                .iter()
                .any(|a| {
                    let admins_only = a["actor_type"] == "OrganizationAdmin"
                        || a["actor_type"] == "RepositoryRole"
                            && a["actor_id"].as_u64() == Some(ADMIN_ROLE);
                    !(admins_only && admin == Some(false))
                })
                .then_some(ReviewGap::Bypass),
        };
        if let Some(gap) = gap {
            if !gaps.contains(&gap) {
                gaps.push(gap);
            }
        }
    }
    gaps.extend(
        found
            .required
            .iter()
            .filter(|(_, app)| app.is_none())
            .map(|(c, _)| ReviewGap::UnboundCheck(c.clone())),
    );
    // GitHub uses the first of these that exists.
    let mut owners = Some(String::new());
    for file in [".github/CODEOWNERS", "CODEOWNERS", "docs/CODEOWNERS"] {
        match gh.raw(&format!("repos/{repo}/contents/{file}?ref={branch}")) {
            Reply::Ok(text) => owners = Some(text),
            Reply::NotFound => continue,
            Reply::Unreadable => owners = None,
        }
        break;
    }
    match owners {
        None => gaps.push(ReviewGap::CodeOwnersUnreadable),
        Some(owners) => gaps.extend(
            REVIEW_PATHS
                .iter()
                .filter(|p| !covers(&owners, p))
                .map(|p| ReviewGap::NoCodeOwners(p)),
        ),
    }
    gaps
}

/// Checks one repository. `connect` makes the GitHub client from the stored token; it is not called
/// for a repository that is not on the allow-list.
pub fn check<G: GitHub>(
    enabled: &Enabled,
    repository: &str,
    credentials: &dyn CredentialStore,
    connect: impl FnOnce(Token) -> Option<G>,
) -> Result<Clearance, Refusal> {
    let repo = settings::repository(repository)
        .filter(|r| enabled.allows(r))
        .ok_or(Refusal::NotEnabled)?;
    let token = credentials
        .get()
        .map_err(Refusal::Credential)?
        .ok_or(Refusal::NoCredential)?;
    let gh = connect(token).ok_or(Refusal::NoGh)?;
    let gh: &dyn GitHub = &gh;

    let info = json(gh, &format!("repos/{repo}"), "the repository")?;
    // A renamed or transferred repository answers under its new name, which the owner has not listed.
    if !info["full_name"]
        .as_str()
        .is_some_and(|n| n.eq_ignore_ascii_case(&repo))
    {
        return Err(Refusal::NotEnabled);
    }
    let branch = info["default_branch"]
        .as_str()
        .filter(|b| plain_branch(b))
        .ok_or(Refusal::Unreadable("the default branch"))?;
    let found = protection(gh, &repo, branch)?;
    runs_on_default_branch(gh, &repo, branch, &found.required)?;
    exposure(gh, enabled, &repo, branch)?;
    let admin = info["permissions"]["admin"].as_bool();
    let review_gaps = review_gaps(gh, &repo, branch, &found, admin);
    Ok(Clearance {
        default_branch: branch.to_string(),
        required_checks: found.required.iter().map(|(c, _)| c.clone()).collect(),
        required: found.required,
        stale_approvals_dismissed: found.stale_approvals_dismissed,
        merge_queue: found.merge_queue,
        review_gaps,
        repository: repo,
    })
}

#[cfg(test)]
#[path = "preflight_tests.rs"]
mod tests;
