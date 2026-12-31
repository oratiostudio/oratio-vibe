//! The guardrails card (docs/specs/managed-program.md 5.3): how the default branch is protected on GitHub, who can get
//! around that, and which security scans are on. GitHub GET queries with the owner's `gh`; no setting is ever changed.
//!
//! Every answer is yes, no or unknown. One that GitHub refused, cut short or shows only to administrators is unknown.

use crate::branch_rules::{self, plain_branch, Rules, ADMIN_ROLE, PAGE};
use crate::git::find_bin;
use crate::landed::{reason, run_gh, slug_of, why_failed, Gh};
use crate::pull_view::plain_text;
use crate::record;
use crate::remote::split_repo;
use crate::Project;
use serde::Serialize;
use serde_json::{json, Value};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const SECS: u64 = 20;
const MAX_BYTES: u64 = 4 * 1024 * 1024;
/// Rulesets whose bypass lists are read.
const MAX_RULESETS: usize = 20;
/// Changes given back to the card.
const MAX_CHANGES: usize = 10;

/// The questions, each asked so that "yes" is the safe answer.
pub const QUESTIONS: [&str; 7] = [
    "protected",
    "pullRequest",
    "checks",
    "noBypass",
    "secretScanning",
    "pushProtection",
    "dependencyAlerts",
];

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Answer {
    pub id: &'static str,
    /// `yes`, `no` or `unknown`.
    pub state: &'static str,
    /// In fixed words.
    pub detail: String,
    /// What the usual steps do not fit: `classic` (classic protection), `noRules`, `plan`, or empty.
    pub cause: &'static str,
}

/// An answer that was another one the last time it was known.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub at: String,
    pub id: String,
    pub from: String,
    pub to: String,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Guardrails {
    /// `ok`, or why nothing was read, as for Landed.
    pub github: &'static str,
    pub note: Option<&'static str>,
    pub slug: Option<String>,
    /// Repository text.
    pub branch: Option<String>,
    pub answers: Vec<Answer>,
    /// The required checks. Repository text.
    pub checks: Vec<String>,
    /// Whether this `gh` login can get around the rules; `None` when that is not known.
    pub you_bypass: Option<bool>,
    /// Whether it is an administrator, who can change them.
    pub admin: Option<bool>,
    /// From the record, newest first.
    pub changes: Vec<Change>,
    /// Why the answers were not saved.
    pub warning: Option<String>,
}

/// One GET, told apart as far as the answers need it.
enum Got {
    Ok(Value),
    /// 204, or no body.
    Empty,
    NotFound,
    /// The plan of the owner has no such feature.
    NotOffered,
    No,
}

/// A GET query and nothing else.
fn ask(gh: &Gh, endpoint: &str) -> Option<crate::landed::Answer> {
    let args = [
        "api",
        "--hostname",
        "github.com",
        "--method",
        "GET",
        endpoint,
    ];
    gh(&args, SECS, MAX_BYTES)
}

fn get(gh: &Gh, endpoint: &str) -> Got {
    let Some(a) = ask(gh, endpoint) else {
        return Got::No;
    };
    if a.success && !a.truncated {
        if a.stdout.trim().is_empty() {
            return Got::Empty;
        }
        return serde_json::from_str(&a.stdout).map_or(Got::No, Got::Ok);
    }
    let said = a.stderr.to_ascii_lowercase();
    if said.contains("http 404") {
        Got::NotFound
    } else if said.contains("http 403") && said.contains("upgrade to github") {
        Got::NotOffered
    } else {
        Got::No
    }
}

/// Ask GitHub. Nothing is started unless `use_gh` is on and the project is on github.com.
pub fn read(project: &Project, use_gh: bool) -> Guardrails {
    let bin = if use_gh { find_bin("gh") } else { None };
    let nothing = |why| Guardrails {
        github: why,
        note: Some(reason(why)),
        ..Default::default()
    };
    match (slug_of(project), use_gh, bin) {
        (None, _, _) => nothing("noRemote"),
        (_, false, _) => nothing("off"),
        (_, _, None) => nothing("noGh"),
        (Some(slug), _, Some(bin)) => {
            let gh = move |a: &[&str], s: u64, m: u64| run_gh(&bin, a, s, m);
            read_with(&gh, &slug).unwrap_or_else(nothing)
        }
    }
}

fn read_with(gh: &Gh, slug: &str) -> Result<Guardrails, &'static str> {
    let answer = ask(gh, &format!("repos/{slug}")).ok_or("unreadable")?;
    let info: Value = serde_json::from_str(&answer.stdout).unwrap_or(Value::Null);
    let slug = info["full_name"]
        .as_str()
        .filter(|n| answer.success && !answer.truncated && split_repo(n).is_some())
        .ok_or_else(|| why_failed(&answer, &info))?;
    let admin = info["permissions"]["admin"].as_bool();
    let branch = info["default_branch"].as_str().filter(|b| plain_branch(b));
    let mut out = Guardrails {
        github: "ok",
        slug: Some(slug.to_string()),
        branch: branch.map(String::from),
        admin,
        ..Default::default()
    };
    match branch {
        Some(branch) => protection(gh, slug, branch, admin, &mut out),
        None => {
            for id in &QUESTIONS[..4] {
                out.say(id, "unknown", "The default branch could not be told");
            }
        }
    }
    let scans = &info["security_and_analysis"];
    for (id, key) in [
        ("secretScanning", "secret_scanning"),
        ("pushProtection", "secret_scanning_push_protection"),
    ] {
        match scans[key]["status"].as_str() {
            Some("enabled") => out.say(id, "yes", ""),
            Some("disabled") => out.say(id, "no", ""),
            _ => out.say(id, "unknown", ONLY_ADMINS),
        }
    }
    match get(gh, &format!("repos/{slug}/vulnerability-alerts")) {
        Got::Empty => out.say("dependencyAlerts", "yes", ""),
        // for others the same answer means that they may not know
        Got::NotFound if admin == Some(true) => out.say("dependencyAlerts", "no", ""),
        _ => out.say("dependencyAlerts", "unknown", ONLY_ADMINS),
    }
    Ok(out)
}

const ONLY_ADMINS: &str = "GitHub did not say; it tells only administrators";
const UNREAD: &str = "The branch rules could not be read";
const NOT_OFFERED: &str = "GitHub does not offer branch rules for this repository on its plan";
const STILL_OPEN: &str =
    "There are rules, but whoever can write can still push to it and rewrite it";
const NO_RULES: &str = "There are no rules to get around";

impl Guardrails {
    fn say(&mut self, id: &'static str, state: &'static str, detail: impl Into<String>) {
        let detail = detail.into();
        self.answers.push(Answer {
            id,
            state,
            detail,
            cause: "",
        });
    }
    fn because(&mut self, cause: &'static str) {
        if let Some(a) = self.answers.last_mut() {
            a.cause = cause;
        }
    }
}

/// Rules that stop something being done to the branch. Others, as an automatic review, protect nothing.
const GUARDS: &[&str] = &[
    "code_scanning",
    "deletion",
    "merge_queue",
    "non_fast_forward",
    "pull_request",
    "required_deployments",
    "required_linear_history",
    "required_signatures",
    "required_status_checks",
    "update",
    "workflows",
];
/// Those of them without which anyone who can write may still push to the branch and rewrite it.
const STOPS_PUSHES: &[&str] = &[
    "code_scanning",
    "merge_queue",
    "non_fast_forward",
    "pull_request",
    "required_status_checks",
    "update",
    "workflows",
];

fn protection(gh: &Gh, slug: &str, branch: &str, admin: Option<bool>, out: &mut Guardrails) {
    let list = get(
        gh,
        &format!("repos/{slug}/rules/branches/{branch}?per_page={PAGE}"),
    );
    let info = match get(gh, &format!("repos/{slug}/branches/{branch}")) {
        Got::Ok(v) => v,
        _ => Value::Null,
    };
    let rules = match list {
        Got::Ok(v) => v,
        // no rulesets there, and classic protection is not offered either
        Got::NotOffered if info["protected"] == false => {
            for id in &QUESTIONS[..4] {
                out.say(id, "no", NOT_OFFERED);
                out.because("plan");
            }
            return;
        }
        _ => Value::Null,
    };
    let Ok(found) = branch_rules::read(&rules, &info) else {
        for id in &QUESTIONS[..4] {
            out.say(id, "unknown", UNREAD);
        }
        return;
    };
    let kinds: BTreeSet<&str> = rules
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| r["type"].as_str())
        .filter(|k| GUARDS.contains(k))
        .collect();
    // GitHub says whether classic protection is on, unless the answer lacks it
    let told = !found.protected || info["protection"]["enabled"].is_boolean();
    // its details are shown only to administrators
    let classic = match found.classic {
        _ if !told => None,
        true => match get(gh, &format!("repos/{slug}/branches/{branch}/protection")) {
            Got::Ok(v) => Some(v),
            _ => None,
        },
        false => Some(Value::Null),
    };
    let classic_says = |key: &str| classic.as_ref().map(|c| c[key].is_object());
    let blocked = |kind: &str, key: &str| {
        kinds.contains(kind)
            || found.classic && classic.as_ref().is_some_and(|c| c[key]["enabled"] == false)
    };
    let bare = kinds.is_empty() && !found.classic;
    if bare {
        // protected, as GitHub sees it, by something that is in neither list
        let state = if told { "no" } else { "unknown" };
        out.say("protected", state, "");
    } else {
        let mut held = Vec::new();
        if blocked("non_fast_forward", "allow_force_pushes") {
            held.push("force pushes");
        }
        if blocked("deletion", "allow_deletions") {
            held.push("deletion");
        }
        let detail = match held.as_slice() {
            [] => String::new(),
            held => format!("Blocks {}", held.join(" and ")),
        };
        let has = |key: &str| classic.as_ref().is_some_and(|c| c[key].is_object());
        let stops = kinds.iter().any(|k| STOPS_PUSHES.contains(k))
            || !found.required.is_empty()
            || held.contains(&"force pushes")
            || has("required_pull_request_reviews")
            || has("restrictions");
        match (stops, &classic) {
            (true, _) => out.say("protected", "yes", detail),
            (false, None) => out.say("protected", "unknown", ONLY_ADMINS),
            (false, Some(_)) => out.say("protected", "no", STILL_OPEN),
        }
    }
    match classic_says("required_pull_request_reviews") {
        // a queue takes only pull requests
        _ if kinds.contains("pull_request") || kinds.contains("merge_queue") => {
            out.say("pullRequest", "yes", "")
        }
        Some(true) => out.say("pullRequest", "yes", ""),
        Some(false) => out.say("pullRequest", "no", ""),
        None => out.say("pullRequest", "unknown", ONLY_ADMINS),
    }
    out.checks = found.required.iter().map(|(c, _)| plain_text(c)).collect();
    let hidden =
        !told || found.classic && !info["protection"]["required_status_checks"].is_object();
    let runs = match (kinds.contains("workflows"), kinds.contains("code_scanning")) {
        (true, _) => "Required workflows have to pass",
        (_, true) => "Code scanning has to pass",
        _ => "",
    };
    match found.required.len() {
        0 if !runs.is_empty() => out.say("checks", "yes", runs),
        0 if hidden => out.say("checks", "unknown", ONLY_ADMINS),
        0 => out.say("checks", "no", ""),
        1 => out.say("checks", "yes", "1 check"),
        n => out.say("checks", "yes", format!("{n} checks")),
    }
    if bare {
        let (state, why) = if told {
            ("no", NO_RULES)
        } else {
            ("unknown", UNREAD)
        };
        out.say("noBypass", state, why);
        out.because(if told { "noRules" } else { "" });
        return;
    }
    bypass(gh, slug, &rules, &found, classic.as_ref(), admin, out);
}

/// Who can get around the rules: this login first, then whom the lists name.
fn bypass(
    gh: &Gh,
    slug: &str,
    rules: &Value,
    found: &Rules,
    classic: Option<&Value>,
    admin: Option<bool>,
    out: &mut Guardrails,
) {
    let guards = rules.as_array().into_iter().flatten();
    let guards = guards.filter(|r| r["type"].as_str().is_some_and(|k| GUARDS.contains(&k)));
    let ids: BTreeSet<Option<u64>> = guards.map(|r| r["ruleset_id"].as_u64()).collect();
    let mut you = Some(false);
    let mut others: BTreeSet<&'static str> = BTreeSet::new();
    let mut hidden = ids.len() > MAX_RULESETS || ids.contains(&None) || classic.is_none();
    // every ruleset said that this login can skip rules only by merging a pull request
    let mut merges_only = true;
    if hidden {
        you = None;
    }
    for id in ids.iter().flatten().take(MAX_RULESETS) {
        let Got::Ok(set) = get(gh, &format!("repos/{slug}/rulesets/{id}")) else {
            hidden = true;
            you = you.filter(|y| *y);
            continue;
        };
        match set["current_user_can_bypass"].as_str() {
            Some("never") => {}
            Some("pull_requests_only") => you = Some(true),
            Some("always" | "exempt") => {
                you = Some(true);
                merges_only = false;
            }
            _ => you = you.filter(|y| *y),
        }
        match set["bypass_actors"].as_array() {
            Some(list) => others.extend(list.iter().map(actor)),
            None => hidden = true,
        }
    }
    if found.classic {
        match classic.map(|c| c["enforce_admins"]["enabled"].as_bool()) {
            Some(Some(true)) => {}
            Some(Some(false)) => {
                others.insert("administrators");
                match admin {
                    Some(true) => {
                        you = Some(true);
                        merges_only = false;
                    }
                    Some(false) => {}
                    None => you = you.filter(|y| *y),
                }
            }
            _ => {
                hidden = true;
                you = you.filter(|y| *y);
            }
        }
        // who may skip the pull request; whether this login is one of them is not said
        let skip = classic.map(|c| {
            c["required_pull_request_reviews"]["bypass_pull_request_allowances"]
                .as_object()
                .is_some_and(|m| {
                    m.values()
                        .any(|v| v.as_array().is_some_and(|a| !a.is_empty()))
                })
        });
        if skip == Some(true) {
            others.insert("people, teams or apps allowed to skip the pull request");
            you = you.filter(|y| *y);
        }
    }
    out.you_bypass = you;
    let named: Vec<&str> = others.iter().copied().collect();
    let named = named.join(", ");
    let login = if merges_only {
        "This gh login can merge a pull request without meeting the rules"
    } else {
        "This gh login can get around the rules"
    };
    let detail = match (you, others.is_empty(), hidden) {
        (Some(true), true, _) => login.to_string(),
        (Some(true), false, _) => format!("{login}. Named in the bypass lists: {named}"),
        (_, false, _) => format!("Named in the bypass lists: {named}"),
        (_, true, true) => "GitHub did not show every bypass list".to_string(),
        (None, true, false) => "Whether this gh login can was not said".to_string(),
        (Some(false), true, false) => String::new(),
    };
    let state = match (you, others.is_empty(), hidden) {
        (Some(true), _, _) | (_, false, _) => "no",
        (Some(false), true, false) => "yes",
        _ => "unknown",
    };
    out.say("noBypass", state, detail);
    if found.classic {
        out.because("classic");
    }
}

/// Without a name: teams and apps are the organization's own.
fn actor(a: &Value) -> &'static str {
    match a["actor_type"].as_str() {
        Some("OrganizationAdmin") => "organization administrators",
        Some("EnterpriseOwner") => "enterprise owners",
        Some("RepositoryRole") if a["actor_id"].as_u64() == Some(ADMIN_ROLE) => "administrators",
        Some("RepositoryRole") => "a repository role",
        Some("Team") => "a team",
        Some("Integration") => "an app",
        Some("DeployKey") => "deploy keys",
        Some("User") => "a person",
        _ => "someone else",
    }
}

// ---- the record ----

pub(crate) const KIND: &str = "guardrails";

type States = BTreeMap<String, String>;

pub(crate) fn valid(data: &Value) -> bool {
    data["answers"].as_object().is_some_and(|m| {
        let known = |v: &Value| v == "yes" || v == "no";
        !m.is_empty() && m.values().all(known)
    })
}

/// The answers in the record so far. A line about another repository than the one before starts over: the folder's
/// remote can be changed.
#[derive(Default)]
struct Known {
    repo: String,
    answers: States,
}

impl Known {
    /// Whether the line is about another repository than the one before it.
    fn turn(&mut self, data: &Value) -> bool {
        let repo = data["repo"].as_str().unwrap_or_default();
        let other = !self.repo.is_empty() && self.repo != repo;
        if other {
            self.answers.clear();
        }
        self.repo = repo.to_string();
        other
    }
}

/// What each line in the record changed, oldest first. The first answer to a question is no change.
pub(crate) fn changes(log: &record::Log) -> Vec<Change> {
    let mut now = Known::default();
    let mut out = Vec::new();
    for e in log.events.iter().filter(|e| e.kind == KIND) {
        now.turn(&e.data);
        for (id, to) in e.data["answers"].as_object().into_iter().flatten() {
            let to = to.as_str().unwrap_or_default().to_string();
            // a question of another version is kept and not shown
            if !QUESTIONS.contains(&id.as_str()) {
                continue;
            }
            let before = now.answers.insert(id.clone(), to.clone());
            if let Some(from) = before.filter(|f| *f != to) {
                out.push(Change {
                    at: e.at.clone(),
                    id: id.clone(),
                    from,
                    to,
                });
            }
        }
    }
    out
}

/// The lines about guardrails that `side` puts in the range (`Equal`), oldest first, in fixed words, and before them what was known when the
/// first one was still to come.
pub(crate) fn lines(log: &record::Log, side: &dyn Fn(&str) -> Ordering) -> Vec<(String, String)> {
    let said = |id: &str| match id {
        "protected" => "default branch protected",
        "pullRequest" => "pull request required",
        "checks" => "checks required",
        "noBypass" => "nobody can bypass the rules",
        "secretScanning" => "secret scanning",
        "pushProtection" => "push protection",
        "dependencyAlerts" => "dependency alerts",
        _ => "a question of another version",
    };
    let words = |answers: &States| {
        let each = answers.iter().map(|(id, v)| format!("{}: {v}", said(id)));
        each.collect::<Vec<_>>().join(", ")
    };
    let mut now = Known::default();
    let mut earlier = None;
    let mut out: Vec<(String, String)> = Vec::new();
    for e in log.events.iter().filter(|e| e.kind == KIND) {
        let other = now.turn(&e.data);
        let new: States = e.data["answers"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(id, v)| (id.clone(), v.as_str().unwrap_or("unknown").to_string()))
            .collect();
        now.answers.extend(new.clone());
        match side(&e.at) {
            Ordering::Equal => {
                let of = if other { "another repository: " } else { "" };
                out.push((e.at.clone(), format!("{of}{}", words(&new))));
            }
            Ordering::Less if out.is_empty() => {
                earlier = Some((
                    e.at.clone(),
                    format!("(known before the range) {}", words(&now.answers)),
                ));
            }
            _ => {}
        }
    }
    earlier.into_iter().chain(out).collect()
}

/// Add a line when a known answer is not what the record says, and give the card the latest changes. An answer that is
/// unknown now changes nothing.
pub fn save(data_dir: &Path, project: &Project, g: &mut Guardrails, now: i64) {
    let path = record::record_file(data_dir, project);
    let known: States = g
        .answers
        .iter()
        .filter(|a| a.state != "unknown")
        .map(|a| (a.id.to_string(), a.state.to_string()))
        .collect();
    let log = if known.is_empty() {
        // nothing was learnt: only what the record says
        record::log_of(data_dir, project)
    } else {
        add(&path, g.slug.as_deref().unwrap_or_default(), known, now)
    };
    match log {
        Ok(log) => g.changes = changes(&log).into_iter().rev().take(MAX_CHANGES).collect(),
        Err(why) => g.warning = Some(why),
    }
}

fn add(path: &Path, repo: &str, known: States, now: i64) -> Result<record::Log, String> {
    record::add_line(path, now, |log| {
        let mut last = Known::default();
        for e in log.events.iter().filter(|e| e.kind == KIND) {
            last.turn(&e.data);
            for (id, state) in e.data["answers"].as_object().into_iter().flatten() {
                let state = state.as_str().unwrap_or_default().to_string();
                last.answers.insert(id.clone(), state);
            }
        }
        last.turn(&json!({ "repo": repo }));
        let new: States = known
            .into_iter()
            .filter(|(id, state)| last.answers.get(id) != Some(state))
            .collect();
        Ok((!new.is_empty()).then(|| (KIND, json!({ "repo": repo, "answers": new }))))
    })
}

/// The yes and no answers in the record about the repository the project has now, and when the last of them was written. Nothing is
/// asked of GitHub.
pub(crate) fn remembered(data_dir: &Path, project: &Project) -> Option<(Guardrails, String)> {
    let slug = slug_of(project)?;
    let log = record::log_of(data_dir, project).ok()?;
    let (mut known, mut at) = (Known::default(), String::new());
    for e in log.events.iter().filter(|e| e.kind == KIND) {
        known.turn(&e.data);
        at.clone_from(&e.at);
        for (id, state) in e.data["answers"].as_object().into_iter().flatten() {
            let state = state.as_str().unwrap_or_default().to_string();
            known.answers.insert(id.clone(), state);
        }
    }
    if !known.repo.eq_ignore_ascii_case(&slug) {
        return None;
    }
    let mut out = Guardrails::default();
    for id in QUESTIONS {
        match known.answers.get(id).map(String::as_str) {
            Some("yes") => out.say(id, "yes", ""),
            Some("no") => out.say(id, "no", ""),
            _ => {}
        }
    }
    (!out.answers.is_empty()).then_some((out, at))
}

#[cfg(test)]
#[path = "guardrails_tests.rs"]
mod tests;
