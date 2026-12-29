//! The Try it page (docs/specs/companion.md, section 13): what the owner said after trying an item or a goal by its own check.
//!
//! The checks are the ones the scan read (`Item::done_when`, `Goal::check`); nothing in the project is read or written here. A mark is one
//! line in the project's permanent record ([`crate::record`]), bound to the words of the check by their digest. For the owner's own window:
//! nothing here goes into a hand-off, a prompt, an MCP answer or an export.

use crate::landed::slug_of;
use crate::record::{self, Event};
use crate::survey::belongs;
use crate::Project;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;

pub(crate) const KIND: &str = "tried";

/// What stands for the words of a check in the record. `None` where its end is cut off ("…"): a line would cover words that were not
/// shown.
pub(crate) fn digest_of(check: &str) -> Option<String> {
    if check.ends_with('…') {
        return None;
    }
    let digest = Sha256::digest(check.as_bytes());
    Some(digest.iter().map(|b| format!("{b:02x}")).collect())
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum On {
    Item,
    Goal,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Verdict {
    Pass,
    Fail,
}

/// What stands for a check as it is written now.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase", tag = "state")]
pub enum Mark {
    /// `at`: when it was marked.
    Pass {
        at: String,
    },
    Fail {
        at: String,
    },
    /// Only a check with other words was marked.
    Changed,
}

/// The marks by `Item::id` and by goal id. What has none was not tried.
#[derive(Serialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Marks {
    pub items: BTreeMap<String, Mark>,
    pub goals: BTreeMap<String, Mark>,
    /// There are marks for a repository, and it cannot be told whether it is this one, so they are left out.
    pub unsure: bool,
}

/// One line of the record.
#[derive(Serialize, Deserialize, Clone, Debug)]
struct Line {
    by: String,
    on: On,
    /// The row id, or `#` and the hash of the row's text when it has none. Of a goal, its id.
    id: String,
    /// The digest of the check's words.
    check: String,
    /// `None` takes the mark back.
    result: Option<Verdict>,
}

pub(crate) fn valid(data: &Value) -> bool {
    Line::deserialize(data).is_ok_and(|l| {
        !l.id.is_empty() && l.check.len() == 64 && l.check.bytes().all(|b| b.is_ascii_hexdigit())
    })
}

/// What a mark is for.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Target {
    on: On,
    id: String,
    check: String,
}

impl Target {
    /// `None` where there is no check, or one that [`digest_of`] refuses.
    fn new(on: On, id: String, check: Option<&str>) -> Option<Target> {
        Some(Target {
            on,
            id,
            check: digest_of(check?)?,
        })
    }

    fn is_of(&self, l: &Line) -> bool {
        l.on == self.on && l.id == self.id
    }
}

/// Each check of the project that can be marked, with the id it has on the page.
fn targets(project: &Project) -> Vec<(&str, Target)> {
    let items = project.items.iter().filter_map(|i| {
        let id = i.row_id.clone().unwrap_or_else(|| format!("#{}", i.hash));
        Some((
            i.id.as_str(),
            Target::new(On::Item, id, i.done_when.as_deref())?,
        ))
    });
    let goals = project.goals.list.iter().filter_map(|g| {
        Some((
            g.id.as_str(),
            Target::new(On::Goal, g.id.clone(), g.check.as_deref())?,
        ))
    });
    items.chain(goals).collect()
}

/// What stands, with the time it was said. For each target the last line counts.
fn standing<'a>(
    events: impl Iterator<Item = &'a Event>,
    repo: Option<&str>,
) -> Vec<(Line, String)> {
    let mut out: Vec<(Line, String)> = vec![];
    for e in events.filter(|e| e.kind == KIND && belongs(e, repo)) {
        let Ok(l) = Line::deserialize(&e.data) else {
            continue;
        };
        out.retain(|(o, _)| (o.on, &o.id, &o.check) != (l.on, &l.id, &l.check));
        if l.result.is_some() {
            out.push((l, e.at.clone()));
        }
    }
    out
}

/// The marks of a project, for the checks as `project` has them.
pub fn read(data_dir: &Path, project: &Project) -> Result<Marks, String> {
    let events = record::events_of(data_dir, project, KIND)?;
    let mut out = Marks::default();
    if events.is_empty() {
        return Ok(out);
    }
    let slug = slug_of(project);
    out.unsure = slug.is_none() && events.iter().any(|e| e.data["repo"].is_string());
    let said = standing(events.iter(), slug.as_deref());
    let all = targets(project);
    for (id, t) in &all {
        let mut of_it = said.iter().filter(|(l, _)| t.is_of(l));
        // a tracker can use one id twice: the mark of the other row does not say that this check changed
        let of_other = |l: &Line| all.iter().any(|(_, o)| o.is_of(l) && o.check == l.check);
        let old = of_it.clone().any(|(l, _)| !of_other(l));
        let mark = match of_it.find(|(l, _)| l.check == t.check) {
            Some((l, at)) if l.result == Some(Verdict::Pass) => Mark::Pass { at: at.clone() },
            Some((_, at)) => Mark::Fail { at: at.clone() },
            None if old => Mark::Changed,
            None => continue,
        };
        match t.on {
            On::Item => out.items.insert(id.to_string(), mark),
            On::Goal => out.goals.insert(id.to_string(), mark),
        };
    }
    Ok(out)
}

/// Save what the owner said after trying a check, or take it back. `project` is as it was shown, so the mark is for the words that were
/// on the page: when the file says others by now, the next scan shows that it has to be tried again. Only for the window: nothing an
/// agent can call may reach this.
pub fn mark(
    data_dir: &Path,
    project: &Project,
    on: On,
    id: &str,
    result: Option<Verdict>,
    now: i64,
) -> Result<(), String> {
    let all = targets(project);
    let (_, target) = all
        .into_iter()
        .find(|(shown, t)| *shown == id && t.on == on)
        .ok_or("this has no check that can be marked")?;
    // taking back names no repository, so that it holds also when git does not answer
    let slug = result.and_then(|_| slug_of(project));
    record::add_line(&record::record_file(data_dir, project), now, |log| {
        if log.truncated {
            return Err("the saved record is larger than the app reads".into());
        }
        let mine = log.events.iter().rev().filter(|e| e.kind == KIND);
        let last = mine
            .filter(|e| result.is_none() || belongs(e, slug.as_deref()))
            .filter_map(|e| Line::deserialize(&e.data).ok())
            .find(|l| target.is_of(l) && l.check == target.check);
        if last.and_then(|l| l.result) == result {
            return Ok(None);
        }
        let mut line = json!(Line {
            by: "owner".into(),
            on,
            id: target.id,
            check: target.check,
            result,
        });
        // the folder can hold another repository later
        line["repo"] = json!(slug);
        Ok(Some((KIND, line)))
    })?;
    Ok(())
}

#[cfg(test)]
#[path = "try_it_tests.rs"]
mod tests;
