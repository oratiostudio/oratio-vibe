//! Goal results (docs/specs/companion.md, section 19): the value the owner measured against the success check of a goal.
//!
//! The owner types it in; the app measures nothing. Each value is one line in the project's permanent record ([`crate::record`]), bound to
//! the words of the check by their digest, as a mark of [`crate::try_it`] is. Nothing in the project is read or written here. For the
//! owner's own window: nothing here goes into a hand-off, a prompt, an MCP answer or an export.

use crate::landed::slug_of;
use crate::program_lead::unseen;
use crate::record::{self, Event};
use crate::survey::belongs;
use crate::try_it::digest_of;
use crate::Project;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub(crate) const KIND: &str = "goalResult";

/// The most characters of a value.
pub const MAX_VALUE: usize = 200;

/// A value that stands.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Measured {
    /// The record line that holds it, to take it back by.
    pub seq: u64,
    pub value: String,
    /// When it was recorded.
    pub at: String,
    /// It was recorded for other words than the check has now.
    pub changed: bool,
}

#[derive(Serialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Results {
    /// By goal id, newest first. What has none was not recorded.
    pub goals: BTreeMap<String, Vec<Measured>>,
    /// There are values for a repository, and it cannot be told whether it is this one, so they are left out.
    pub unsure: bool,
}

/// One line of the record: a value with the digest of its check, or `takes`, the `seq` of a value that is taken back.
#[derive(Serialize, Deserialize, Clone, Debug)]
struct Line {
    by: String,
    goal: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    check: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    takes: Option<u64>,
}

pub(crate) fn valid(data: &Value) -> bool {
    Line::deserialize(data).is_ok_and(|l| {
        !l.goal.is_empty()
            && match (&l.check, &l.value, l.takes) {
                (Some(check), Some(value), None) => {
                    check.len() == 64
                        && check.bytes().all(|b| b.is_ascii_hexdigit())
                        && allowed(value)
                }
                (None, None, Some(_)) => true,
                _ => false,
            }
    })
}

/// One line of text with something to see in it, and no character that hides or reorders what is shown.
pub(crate) fn allowed(value: &str) -> bool {
    // the two signs that pick how an emoji is drawn come with "✔️" and "⚠️", and are nothing to see alone
    let style = |c: char| matches!(c, '\u{fe0e}' | '\u{fe0f}');
    let odd = |c: char| {
        c.is_control() || (unseen(c) && !style(c)) || matches!(c, '\u{2028}' | '\u{2029}')
    };
    value.chars().any(|c| !c.is_whitespace() && !style(c))
        && value.chars().count() <= MAX_VALUE
        && !value.chars().any(odd)
}

/// The value lines that were not taken back, oldest first.
fn standing(events: &[Event]) -> Vec<(Line, &Event)> {
    let mut out: Vec<(Line, &Event)> = vec![];
    for e in events.iter().filter(|e| e.kind == KIND) {
        let Ok(l) = Line::deserialize(&e.data) else {
            continue;
        };
        match l.takes {
            Some(seq) => out.retain(|(o, of)| (of.seq, &o.goal) != (seq, &l.goal)),
            None => out.push((l, e)),
        }
    }
    out
}

/// The values of a project's goals, told apart by the checks as `project` has them.
pub fn read(data_dir: &Path, project: &Project) -> Result<Results, String> {
    let events = record::events_of(data_dir, project, KIND)?;
    let mut out = Results::default();
    if events.is_empty() {
        return Ok(out);
    }
    let slug = slug_of(project);
    let all = standing(&events);
    out.unsure = slug.is_none() && all.iter().any(|(_, e)| e.data["repo"].is_string());
    let checks: BTreeSet<(&str, String)> = project
        .goals
        .list
        .iter()
        .filter_map(|g| Some((g.id.as_str(), digest_of(g.check.as_deref()?)?)))
        .collect();
    let mine = all.into_iter().filter(|(_, e)| belongs(e, slug.as_deref()));
    for (l, e) in mine.rev() {
        let (Some(check), Some(value)) = (l.check, l.value) else {
            continue;
        };
        let changed = !checks.contains(&(l.goal.as_str(), check));
        out.goals.entry(l.goal).or_default().push(Measured {
            seq: e.seq,
            value,
            at: e.at.clone(),
            changed,
        });
    }
    Ok(out)
}

fn add(data_dir: &Path, project: &Project, line: Value, now: i64) -> Result<(), String> {
    record::add_line(&record::record_file(data_dir, project), now, |_| {
        Ok(Some((KIND, line)))
    })?;
    Ok(())
}

/// Save the value the owner measured for a goal. `project` is as it was shown, so the value is for the words of the check that were on the
/// page. Only for the window: nothing an agent can call may reach this.
pub fn record(
    data_dir: &Path,
    project: &Project,
    id: &str,
    value: &str,
    now: i64,
) -> Result<(), String> {
    let value = value.trim();
    if !allowed(value) {
        return Err(format!(
            "a value is one line of 1 to {MAX_VALUE} characters, without hidden characters"
        ));
    }
    let check = project
        .goals
        .list
        .iter()
        .find(|g| g.id == id)
        .and_then(|g| digest_of(g.check.as_deref()?))
        .ok_or("this goal has no success check that a value can be recorded for")?;
    let mut line = json!(Line {
        by: "owner".into(),
        goal: id.into(),
        check: Some(check),
        value: Some(value.into()),
        takes: None,
    });
    // the folder can hold another repository later
    line["repo"] = json!(slug_of(project));
    add(data_dir, project, line, now)
}

/// Take a value back. Its line stays in the record, and the value is not shown any more. Does not ask which repository it is for, so that
/// it holds also when git does not answer: the line is named by its `seq`.
pub fn take_back(
    data_dir: &Path,
    project: &Project,
    id: &str,
    seq: u64,
    now: i64,
) -> Result<(), String> {
    let events = record::events_of(data_dir, project, KIND)?;
    let there = standing(&events)
        .iter()
        .any(|(l, e)| e.seq == seq && l.goal == id);
    if !there {
        return Ok(());
    }
    let line = json!(Line {
        by: "owner".into(),
        goal: id.into(),
        check: None,
        value: None,
        takes: Some(seq),
    });
    add(data_dir, project, line, now)
}

#[cfg(test)]
#[path = "goal_results_tests.rs"]
mod tests;
