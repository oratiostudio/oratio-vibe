//! The Operate checklist (docs/specs/companion.md, section 20): monitoring, backup and incident lines for a project that the owner says
//! runs a service, and the owner's marks on them.
//!
//! The app checks nothing and asks no service. Switching the list on and each mark are lines in the project's permanent record
//! ([`crate::record`]), a mark bound to the words of its line by their digest, as in [`crate::try_it`]. Nothing in the project is read
//! or written here. For the owner's own window: nothing here goes into a hand-off, a prompt, an MCP answer or an export.

use crate::goal_results::{allowed, MAX_VALUE};
use crate::landed::slug_of;
use crate::record::{self, Event, Log};
use crate::survey::belongs;
use crate::try_it::digest_of;
use crate::Project;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::OnceLock;

pub(crate) const KIND: &str = "operate";

/// The most characters of a note.
pub const MAX_NOTE: usize = MAX_VALUE;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Group {
    Monitoring,
    Backup,
    Incident,
}

#[derive(Deserialize)]
struct Built {
    id: String,
    group: Group,
    text: String,
    /// The words of the work item that would do it.
    item: String,
}

fn lines() -> &'static [Built] {
    static ALL: OnceLock<Vec<Built>> = OnceLock::new();
    ALL.get_or_init(|| serde_json::from_str(include_str!("operate.json")).expect("fixed text"))
}

/// The owner's mark that a line is done.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct Done {
    /// The record line that holds it, to take it back by.
    pub seq: u64,
    /// When it was marked.
    pub at: String,
    pub note: Option<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub id: String,
    pub group: Group,
    pub text: String,
    pub item: String,
    /// `None`: not done.
    pub done: Option<Done>,
    /// The `seq` of a mark that was made for other words than the line has now, to take it back by.
    pub earlier: Option<u64>,
}

#[derive(Serialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Page {
    /// The owner said that the project runs a service.
    pub on: bool,
    /// Empty while off.
    pub lines: Vec<Line>,
    /// There are marks for a repository, and it cannot be told whether it is this one, so they are left out.
    pub unsure: bool,
}

/// One line of the record: the switch (`on` alone), a mark (`check`, with a note or none), or `takes`, the `seq` of a mark that is taken
/// back.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
struct Entry {
    by: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    on: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    check: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    takes: Option<u64>,
}

pub(crate) fn valid(data: &Value) -> bool {
    Entry::deserialize(data).is_ok_and(|e| match (e.on, &e.id, &e.check, e.takes) {
        (Some(_), None, None, None) => e.note.is_none(),
        (None, Some(id), Some(check), None) => {
            !id.is_empty()
                && check.len() == 64
                && check.bytes().all(|b| b.is_ascii_hexdigit())
                && e.note.as_deref().is_none_or(allowed)
        }
        (None, Some(id), None, Some(_)) => !id.is_empty() && e.note.is_none(),
        _ => false,
    })
}

/// The switch is for the folder, so that it does not depend on git answering.
fn switched(events: &[Event]) -> bool {
    let mine = events.iter().rev().filter(|e| e.kind == KIND);
    mine.filter_map(|e| Entry::deserialize(&e.data).ok())
        .find_map(|e| e.on)
        .unwrap_or(false)
}

/// A mark that was not taken back.
struct Mark<'a> {
    id: String,
    check: String,
    note: Option<String>,
    event: &'a Event,
}

impl Mark<'_> {
    fn repo(&self) -> Option<&str> {
        self.event.data["repo"].as_str()
    }
}

/// The marks that stand, oldest first. A mark takes the place of the earlier ones of its line for the same repository, or where either
/// names none.
fn standing(events: &[Event]) -> Vec<Mark<'_>> {
    let mut out: Vec<Mark> = vec![];
    for e in events.iter().filter(|e| e.kind == KIND) {
        let Ok(l) = Entry::deserialize(&e.data) else {
            continue;
        };
        match (l.id, l.check, l.takes) {
            (Some(id), _, Some(seq)) => out.retain(|m| (m.event.seq, &m.id) != (seq, &id)),
            (Some(id), Some(check), None) => {
                let repo = e.data["repo"].as_str();
                let other = |m: &Mark| matches!((m.repo(), repo), (Some(a), Some(b)) if !a.eq_ignore_ascii_case(b));
                out.retain(|m| m.id != id || other(m));
                out.push(Mark {
                    id,
                    check,
                    note: l.note,
                    event: e,
                });
            }
            _ => {}
        }
    }
    out
}

/// The page of a project.
pub fn read(data_dir: &Path, project: &Project) -> Result<Page, String> {
    let events = record::events_of(data_dir, project, KIND)?;
    let mut out = Page {
        on: switched(&events),
        ..Page::default()
    };
    if !out.on {
        return Ok(out);
    }
    let slug = slug_of(project);
    let marks = standing(&events);
    out.unsure = slug.is_none() && marks.iter().any(|m| m.repo().is_some());
    for b in lines() {
        let mine = marks
            .iter()
            .rfind(|m| m.id == b.id && belongs(m.event, slug.as_deref()));
        let now = digest_of(&b.text);
        let (done, earlier) = match mine {
            Some(m) if Some(&m.check) == now.as_ref() => {
                let done = Done {
                    seq: m.event.seq,
                    at: m.event.at.clone(),
                    note: m.note.clone(),
                };
                (Some(done), None)
            }
            other => (None, other.map(|m| m.event.seq)),
        };
        out.lines.push(Line {
            id: b.id.clone(),
            group: b.group,
            text: b.text.clone(),
            item: b.item.clone(),
            done,
            earlier,
        });
    }
    Ok(out)
}

fn add(
    data_dir: &Path,
    project: &Project,
    now: i64,
    make: impl FnOnce(&Log) -> Result<Option<Value>, String>,
) -> Result<(), String> {
    record::add_line(&record::record_file(data_dir, project), now, |log| {
        if log.truncated {
            return Err("the saved record is larger than the app reads".into());
        }
        Ok(make(log)?.map(|line| (KIND, line)))
    })?;
    Ok(())
}

/// Say that the project runs a service, or that it does not. Marks stay in the record while it is off. Only for the window: nothing an
/// agent can call may reach this.
pub fn set_on(data_dir: &Path, project: &Project, on: bool, now: i64) -> Result<(), String> {
    add(data_dir, project, now, |log| {
        Ok((switched(&log.events) != on).then(|| {
            json!(Entry {
                by: "owner".into(),
                on: Some(on),
                ..Entry::default()
            })
        }))
    })
}

/// Mark a line done, with a note or none. Adds a line to the record. Only for the window, as [`set_on`].
pub fn mark(
    data_dir: &Path,
    project: &Project,
    id: &str,
    note: &str,
    now: i64,
) -> Result<(), String> {
    let line = lines()
        .iter()
        .find(|b| b.id == id)
        .ok_or("the checklist has no such line")?;
    let note = Some(note.trim()).filter(|n| !n.is_empty());
    if note.is_some_and(|n| !allowed(n)) {
        return Err(format!(
            "a note is one line of at most {MAX_NOTE} characters, without hidden characters"
        ));
    }
    let slug = slug_of(project);
    let check = digest_of(&line.text);
    add(data_dir, project, now, |log| {
        if !switched(&log.events) {
            return Err("the checklist is off for this project".into());
        }
        let there = standing(&log.events).iter().rev().any(|m| {
            m.id == id
                && belongs(m.event, slug.as_deref())
                && Some(&m.check) == check.as_ref()
                && m.note.as_deref() == note
        });
        if there {
            return Ok(None);
        }
        let mut entry = json!(Entry {
            by: "owner".into(),
            id: Some(id.into()),
            check: check.clone(),
            note: note.map(String::from),
            ..Entry::default()
        });
        // the folder can hold another repository later
        entry["repo"] = json!(slug);
        Ok(Some(entry))
    })
}

/// Take back the mark that the page showed, named by its `seq`, so that git is not asked and no other mark is touched. Its line stays in
/// the record. Only for the window, as [`set_on`].
pub fn take_back(
    data_dir: &Path,
    project: &Project,
    id: &str,
    seq: u64,
    now: i64,
) -> Result<(), String> {
    add(data_dir, project, now, |log| {
        let there = standing(&log.events)
            .iter()
            .any(|m| m.event.seq == seq && m.id == id);
        Ok(there.then(|| {
            json!(Entry {
                by: "owner".into(),
                id: Some(id.into()),
                takes: Some(seq),
                ..Entry::default()
            })
        }))
    })
}

#[cfg(test)]
#[path = "operate_tests.rs"]
mod tests;
