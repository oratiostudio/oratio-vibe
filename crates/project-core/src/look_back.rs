//! Look back (docs/specs/companion.md, section 21): what the owner learned from a finished milestone, and each lesson as a rule for the
//! project's `AGENTS.md`, to copy by hand.
//!
//! Each lesson is one line in the project's permanent record ([`crate::record`]), bound to the milestone's text by its digest. The app
//! writes nothing into the project: it only reads `AGENTS.md`, to say whether the rule is in it. For the owner's own window: nothing
//! here goes into a hand-off, a prompt, an MCP answer or an export.

use crate::discovery::{file, Unread};
use crate::goal_results::{allowed, MAX_VALUE};
use crate::landed::slug_of;
use crate::model::{Kind, State};
use crate::record::{self, Event};
use crate::survey::belongs;
use crate::Project;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub(crate) const KIND: &str = "lookBack";

/// The most characters of a lesson.
pub const MAX_LESSON: usize = MAX_VALUE;
/// The most lessons that stand for one milestone.
pub const MAX_LESSONS: usize = 20;
const AGENTS: &str = "AGENTS.md";

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Lesson {
    /// The record line that holds it, to take it back by.
    pub seq: u64,
    pub text: String,
    /// When it was written.
    pub at: String,
    /// The line to copy into `AGENTS.md`.
    pub rule: String,
    /// `AGENTS.md` has exactly that line. `None`: the file could not be read.
    pub there: Option<bool>,
}

#[derive(Serialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Page {
    /// By milestone text, oldest first. What has none is left out.
    pub milestones: BTreeMap<String, Vec<Lesson>>,
    /// Why `AGENTS.md` could not be read.
    pub unread: Option<Unread>,
    /// There are lessons for a repository, and it cannot be told whether it is this one, so they are left out.
    pub unsure: bool,
}

/// One line of the record: a lesson with the digest of its milestone, or `takes`, the `seq` of a lesson that is taken back.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
struct Line {
    by: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    milestone: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    lesson: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    takes: Option<u64>,
}

pub(crate) fn valid(data: &Value) -> bool {
    Line::deserialize(data).is_ok_and(|l| match (&l.milestone, &l.lesson, l.takes) {
        (Some(milestone), Some(lesson), None) => {
            milestone.len() == 64
                && milestone.bytes().all(|b| b.is_ascii_hexdigit())
                && allowed(lesson)
        }
        (None, None, Some(_)) => true,
        _ => false,
    })
}

fn digest(milestone: &str) -> String {
    let digest = Sha256::digest(milestone.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// A lesson that was not taken back.
struct Said<'a> {
    milestone: String,
    lesson: String,
    event: &'a Event,
}

/// Oldest first.
fn standing(events: &[Event]) -> Vec<Said<'_>> {
    let mut out: Vec<Said> = vec![];
    for e in events.iter().filter(|e| e.kind == KIND) {
        let Ok(l) = Line::deserialize(&e.data) else {
            continue;
        };
        match (l.milestone, l.lesson, l.takes) {
            (_, _, Some(seq)) => out.retain(|s| s.event.seq != seq),
            (Some(milestone), Some(lesson), None) => out.push(Said {
                milestone,
                lesson,
                event: e,
            }),
            _ => {}
        }
    }
    out
}

/// The lessons of the milestones that the project's files name now.
pub fn read(data_dir: &Path, project: &Project) -> Result<Page, String> {
    let events = record::events_of(data_dir, project, KIND)?;
    let mut out = Page::default();
    if events.is_empty() {
        return Ok(out);
    }
    let slug = slug_of(project);
    let all = standing(&events);
    out.unsure = slug.is_none() && all.iter().any(|s| s.event.data["repo"].is_string());
    let names: BTreeSet<&String> = project
        .planned
        .values()
        .filter_map(|p| p.milestone.as_ref())
        .collect();
    let names: BTreeMap<String, &String> = names.into_iter().map(|n| (digest(n), n)).collect();
    let mine: Vec<(&String, Said)> = all
        .into_iter()
        .filter(|s| belongs(s.event, slug.as_deref()))
        .filter_map(|s| Some((*names.get(&s.milestone)?, s)))
        .collect();
    if mine.is_empty() {
        return Ok(out);
    }
    // links and files that are too long are refused
    let agents = file(Path::new(&project.path), AGENTS);
    out.unread = agents.as_ref().err().copied();
    let agents = agents.map(Option::unwrap_or_default);
    for (name, s) in mine {
        let rule = format!("- {}", s.lesson);
        let there = agents.as_ref().ok().map(|text| {
            let text = text.trim_start_matches('\u{feff}');
            text.lines().any(|l| l.trim() == rule)
        });
        out.milestones
            .entry(name.clone())
            .or_default()
            .push(Lesson {
                seq: s.event.seq,
                text: s.lesson,
                at: s.event.at.clone(),
                rule,
                there,
            });
    }
    Ok(out)
}

/// The milestone has rows and every one of them is done. `project` is as it was shown.
fn finished(project: &Project, milestone: &str) -> bool {
    let mut rows = project
        .items
        .iter()
        .filter(|i| matches!(i.kind, Kind::Checkbox | Kind::Table | Kind::Bullet))
        .filter(|i| {
            let said = project.planned.get(&i.id);
            said.and_then(|p| p.milestone.as_deref()) == Some(milestone)
        })
        .peekable();
    rows.peek().is_some() && rows.all(|i| i.state == State::Done)
}

/// What follows `marker`, when it stands as a word of its own.
fn after<'a>(text: &'a str, marker: &str) -> Option<&'a str> {
    let rest = text.strip_prefix(marker)?;
    (rest.is_empty() || rest.starts_with(char::is_whitespace)).then(|| rest.trim_start())
}

/// The words of a lesson without a list marker (`-`, `*`, `+`, `1.`, `1)`) in front of them, and the task box after it.
fn unlisted(text: &str) -> &str {
    let digits = text.len() - text.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let numbered = (1..=9).contains(&digits) && text[digits..].starts_with(['.', ')']);
    // a box without a marker in front is part of the words
    let Some(rest) = ["-", "*", "+"]
        .iter()
        .find_map(|m| after(text, m))
        .or_else(|| after(text, text.get(..digits + 1).filter(|_| numbered)?))
    else {
        return text;
    };
    ["[ ]", "[x]", "[X]"]
        .iter()
        .find_map(|m| after(rest, m))
        .unwrap_or(rest)
}

/// Save a lesson of a finished milestone. Only for the window: nothing an agent can call may reach this.
pub fn add(
    data_dir: &Path,
    project: &Project,
    milestone: &str,
    lesson: &str,
    now: i64,
) -> Result<(), String> {
    // typed or pasted as a list line already: the rule gets one marker, not two
    let lesson = unlisted(lesson.trim());
    if !allowed(lesson) {
        return Err(format!(
            "a lesson is one line of 1 to {MAX_LESSON} characters, without hidden characters"
        ));
    }
    if !finished(project, milestone) {
        return Err("a lesson can be written once every item of the milestone is done".into());
    }
    let slug = slug_of(project);
    let milestone = digest(milestone);
    record::add_line(&record::record_file(data_dir, project), now, |log| {
        if log.truncated {
            return Err("the saved record is larger than the app reads".into());
        }
        let mine: Vec<Said> = standing(&log.events)
            .into_iter()
            .filter(|s| s.milestone == milestone && belongs(s.event, slug.as_deref()))
            .collect();
        // lessons that are hidden here would be written again, and past the limit
        if slug.is_none()
            && standing(&log.events)
                .iter()
                .any(|s| s.event.data["repo"].is_string())
        {
            return Err(
                "the GitHub address of this project could not be read, so no lesson is added now"
                    .into(),
            );
        }
        if mine.iter().any(|s| s.lesson == lesson) {
            return Ok(None);
        }
        if mine.len() >= MAX_LESSONS {
            return Err(format!("a milestone has at most {MAX_LESSONS} lessons"));
        }
        let mut line = json!(Line {
            by: "owner".into(),
            milestone: Some(milestone.clone()),
            lesson: Some(lesson.into()),
            takes: None,
        });
        // the folder can hold another repository later
        line["repo"] = json!(slug);
        Ok(Some((KIND, line)))
    })?;
    Ok(())
}

/// Take back the lesson that the page showed, named by its `seq`, so that git is not asked. Its line stays in the record. Only for the
/// window, as [`add`].
pub fn take_back(data_dir: &Path, project: &Project, seq: u64, now: i64) -> Result<(), String> {
    record::add_line(&record::record_file(data_dir, project), now, |log| {
        if log.truncated {
            return Err("the saved record is larger than the app reads".into());
        }
        let there = standing(&log.events).iter().any(|s| s.event.seq == seq);
        Ok(there.then(|| {
            let line = Line {
                by: "owner".into(),
                takes: Some(seq),
                ..Line::default()
            };
            (KIND, json!(line))
        }))
    })?;
    Ok(())
}

#[cfg(test)]
#[path = "look_back_tests.rs"]
mod tests;
