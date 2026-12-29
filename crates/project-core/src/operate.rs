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
use std::collections::BTreeMap;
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
    /// It was marked done for other words than it has now.
    pub changed: bool,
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

/// One line of the record: the switch (`on` alone), or a mark.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
struct Entry {
    by: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    on: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    check: Option<String>,
    /// `false` takes the mark back.
    #[serde(skip_serializing_if = "Option::is_none")]
    done: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<String>,
}

pub(crate) fn valid(data: &Value) -> bool {
    Entry::deserialize(data).is_ok_and(|e| match (e.on, &e.id, &e.check, e.done) {
        (Some(_), None, None, None) => e.note.is_none(),
        (None, Some(id), Some(check), Some(done)) => {
            !id.is_empty()
                && check.len() == 64
                && check.bytes().all(|b| b.is_ascii_hexdigit())
                && e.note.as_deref().is_none_or(|n| done && allowed(n))
        }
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

/// The last mark line of `id` for this repository, with its time.
fn last<'a>(events: &'a [Event], id: &str, repo: Option<&str>) -> Option<(Entry, &'a str)> {
    let mine = events
        .iter()
        .rev()
        .filter(|e| e.kind == KIND && belongs(e, repo));
    mine.filter_map(|e| Some((Entry::deserialize(&e.data).ok()?, e.at.as_str())))
        .find(|(l, _)| l.id.as_deref() == Some(id))
}

/// Whether a mark that was made for a repository was not taken back.
fn stands_elsewhere(events: &[Event]) -> bool {
    let mut marks = BTreeMap::new();
    for e in events.iter().filter(|e| e.kind == KIND) {
        if let Ok(Entry {
            id: Some(id), done, ..
        }) = Entry::deserialize(&e.data)
        {
            marks.insert((id, e.data["repo"].as_str()), done);
        }
    }
    marks
        .iter()
        .any(|((_, repo), done)| repo.is_some() && *done == Some(true))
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
    out.unsure = slug.is_none() && stands_elsewhere(&events);
    for b in lines() {
        let mark = last(&events, &b.id, slug.as_deref()).filter(|(l, _)| l.done == Some(true));
        let now = digest_of(&b.text);
        let changed = mark.as_ref().is_some_and(|(l, _)| l.check != now);
        let done = mark.filter(|_| !changed).map(|(l, at)| Done {
            at: at.to_string(),
            note: l.note,
        });
        out.lines.push(Line {
            id: b.id.clone(),
            group: b.group,
            text: b.text.clone(),
            item: b.item.clone(),
            done,
            changed,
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

/// Mark a line done, with a note or none, or take the mark back. Adds a line to the record. Only for the window, as [`set_on`].
pub fn mark(
    data_dir: &Path,
    project: &Project,
    id: &str,
    done: bool,
    note: &str,
    now: i64,
) -> Result<(), String> {
    let line = lines()
        .iter()
        .find(|b| b.id == id)
        .ok_or("the checklist has no such line")?;
    let note = Some(note.trim()).filter(|n| done && !n.is_empty());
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
        // the mark that the page showed; when git does not answer now, the last one of this line
        let mut mine = log.events.iter().rev().filter(|e| {
            e.kind == KIND && ((!done && slug.is_none()) || belongs(e, slug.as_deref()))
        });
        let before = mine.find_map(|e| {
            let l = Entry::deserialize(&e.data).ok()?;
            (l.id.as_deref() == Some(id)).then(|| (l, e.data["repo"].as_str()))
        });
        let same = match &before {
            Some((l, _)) if l.done == Some(true) => {
                done && l.check == check && l.note.as_deref() == note
            }
            _ => !done,
        };
        if same {
            return Ok(None);
        }
        let mut entry = json!(Entry {
            by: "owner".into(),
            on: None,
            id: Some(id.into()),
            check: check.clone(),
            done: Some(done),
            note: note.map(String::from),
        });
        // the folder can hold another repository later; a mark is taken back for the one it was made for
        entry["repo"] = match before {
            Some((_, of)) if !done => json!(of),
            _ => json!(slug),
        };
        Ok(Some(entry))
    })
}

#[cfg(test)]
#[path = "operate_tests.rs"]
mod tests;
