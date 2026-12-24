//! What GitHub's answers say about the protection of a branch: the active rules (rulesets) and classic protection. The
//! lead runner's check before a job and the guardrails card read them with the same rules; each asks GitHub itself.

use serde_json::Value;
use std::collections::BTreeSet;

/// The rules are asked for in one page of this many. A full page may leave some out.
pub const PAGE: usize = 100;
/// GitHub's repository role id for admin, as ruleset bypass lists give it.
pub const ADMIN_ROLE: u64 = 5;

/// Each required check, and the app it is bound to.
pub type Required = Vec<(String, Option<i64>)>;

/// An answer that does not have the shape it should.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unclear {
    Rules,
    Branch,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Rules {
    pub required: Required,
    pub code_owner_review: bool,
    pub stale_approvals_dismissed: bool,
    pub merge_queue: bool,
    /// The rulesets that ask for checks, a pull request or a merge queue.
    pub rulesets: BTreeSet<u64>,
    /// GitHub calls the branch protected, by a ruleset or classic protection.
    pub protected: bool,
    /// Classic protection is on for it.
    pub classic: bool,
}

/// The active rules, unless the list may have been cut short.
pub fn whole(rules: &Value) -> Option<&Vec<Value>> {
    rules.as_array().filter(|r| r.len() < PAGE)
}

/// A branch name that can go into a request path unchanged.
pub fn plain_branch(b: &str) -> bool {
    !b.is_empty()
        && b.len() <= 200
        && !b.contains("..")
        && !b.starts_with(['/', '-', '.'])
        && !b.ends_with('/')
        && b.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.' | b'/'))
}

fn require(list: &mut Required, context: &str, app: Option<i64>) {
    let app = app.filter(|a| *a > 0);
    match list.iter_mut().find(|(c, _)| c == context) {
        Some(entry) => entry.1 = entry.1.or(app),
        None => list.push((context.to_string(), app)),
    }
}

/// `rules` from `rules/branches/{branch}` and `info` from `branches/{branch}`.
pub fn read(rules: &Value, info: &Value) -> Result<Rules, Unclear> {
    let rules = whole(rules).ok_or(Unclear::Rules)?;
    let mut found = Rules {
        protected: info["protected"].as_bool().ok_or(Unclear::Branch)?,
        ..Default::default()
    };
    for rule in rules {
        let kind = rule["type"].as_str().ok_or(Unclear::Rules)?;
        let parameters = &rule["parameters"];
        match kind {
            "required_status_checks" => {
                let checks = parameters["required_status_checks"]
                    .as_array()
                    .ok_or(Unclear::Rules)?;
                for c in checks {
                    let context = c["context"].as_str().ok_or(Unclear::Rules)?;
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
        found.rulesets.insert(id.ok_or(Unclear::Rules)?);
    }
    let classic = &info["protection"];
    found.classic = found.protected && classic["enabled"].as_bool() == Some(true);
    let status = &classic["required_status_checks"];
    let enforced = found.protected
        && classic["enabled"].as_bool() != Some(false)
        && status["enforcement_level"]
            .as_str()
            .is_some_and(|l| l != "off");
    if enforced {
        for context in status["contexts"].as_array().into_iter().flatten() {
            let context = context.as_str().ok_or(Unclear::Branch)?;
            let app = status["checks"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|c| c["context"].as_str() == Some(context))
                .and_then(|c| c["app_id"].as_i64());
            require(&mut found.required, context, app);
        }
    }
    Ok(found)
}
