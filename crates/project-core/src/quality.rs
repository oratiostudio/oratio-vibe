//! The Quality bar page (docs/specs/companion.md, section 12): a built-in checklist of security, privacy, accessibility and speed checks
//! for the kind of app the owner named in the survey, and what the project's `QUALITY.md` says is done. The app runs none of the checks.
//! Read-only, and for the owner's own window: nothing here goes into a hand-off, a prompt, an MCP answer or an export.

use crate::design_doc::shown;
use crate::discovery::{file, Unread};
use crate::program_lead::unseen;
use crate::{survey, Project};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::OnceLock;

/// The places the file is looked for, the first that is there is read.
pub const FILES: [&str; 2] = ["QUALITY.md", "docs/QUALITY.md"];
/// The longest note shown, in characters.
const MAX_NOTE: usize = 300;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Area {
    Security,
    Privacy,
    Accessibility,
    Speed,
}

#[derive(Deserialize)]
struct Built {
    id: String,
    area: Area,
    text: String,
}

/// By the ids of the survey's "kind" choices.
fn lists() -> &'static BTreeMap<String, Vec<Built>> {
    static ALL: OnceLock<BTreeMap<String, Vec<Built>>> = OnceLock::new();
    ALL.get_or_init(|| serde_json::from_str(include_str!("quality.json")).expect("fixed text"))
}

/// What the file says of one check.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Said {
    Done,
    NotDone,
    /// No line names it.
    Missing,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    pub id: String,
    pub area: Area,
    /// The app's own words.
    pub text: String,
    pub said: Said,
    /// What the file says behind the id.
    pub note: Option<String>,
    /// The note says more.
    pub cut: bool,
    pub line: Option<u32>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Quality {
    /// The id of the survey's choice; `None` when there is no answer, or one in the owner's own words.
    pub kind: Option<String>,
    /// `None`: the project has no such file.
    pub file: Option<String>,
    pub unread: Option<Unread>,
    /// Empty when the kind is not known.
    pub checks: Vec<Check>,
    /// Checkbox lines of the file that are not in the form or name no check of this list.
    pub others: u32,
    /// What to copy, unticked: the whole file, or for a file that is there only the checks no line names, so that adding them unticks
    /// nothing. Empty when the kind is not known or nothing is missing.
    pub template: String,
}

/// The page as the record and the files of a checked-out project say now.
pub fn read(data_dir: &Path, project: &Project) -> Result<Quality, String> {
    let survey = survey::read(data_dir, project)?;
    let kind = survey.answers.get("kind").and_then(|a| a.choice.as_deref());
    Ok(page(Path::new(&project.path), kind))
}

fn page(root: &Path, kind: Option<&str>) -> Quality {
    let Some((kind, list)) = kind.and_then(|k| lists().get_key_value(k)) else {
        return Quality::default();
    };
    let mut page = Quality {
        kind: Some(kind.clone()),
        checks: list
            .iter()
            .map(|b| Check {
                id: b.id.clone(),
                area: b.area,
                text: b.text.clone(),
                said: Said::Missing,
                note: None,
                cut: false,
                line: None,
            })
            .collect(),
        ..Quality::default()
    };
    for rel in FILES {
        match file(root, rel) {
            Ok(None) => continue,
            Ok(Some(text)) => mark(&mut page, &text),
            Err(e) => page.unread = Some(e),
        }
        page.file = Some(rel.into());
        break;
    }
    let named = page.checks.iter().filter(|c| c.said != Said::Missing);
    let named: Vec<&str> = named.map(|c| c.id.as_str()).collect();
    let missing: Vec<&Built> = list.iter().filter(|b| !named.contains(&&*b.id)).collect();
    if !missing.is_empty() {
        page.template = template(&missing, page.file.is_none());
    }
    page
}

/// The only form that counts: `- [x] ID` or `- [ ] ID`, at the start of the line, with `: a note` behind it if wanted.
fn mark(page: &mut Quality, md: &str) {
    static R: OnceLock<[Regex; 2]> = OnceLock::new();
    let [strict, any] = R.get_or_init(|| {
        [
            r"^- \[([ xX])\] ([A-Z0-9-]+)(?::(.*))?$",
            r"^[\s>]*(?:[-*+]|\d+[.)])\s*\[[ xX]?\]",
        ]
        .map(|r| Regex::new(r).unwrap())
    });
    for (number, line) in shown(md.trim_start_matches('\u{feff}')) {
        let found = strict.captures(line.trim_end()).and_then(|c| {
            let check = page.checks.iter_mut().find(|x| x.id == c[2])?;
            Some((check, c))
        });
        let Some((check, c)) = found else {
            page.others += u32::from(any.is_match(&line));
            continue;
        };
        let done = &c[1] != " ";
        // of two lines for one check, one that is not ticked counts
        if check.said == Said::Missing || (check.said == Said::Done && !done) {
            check.said = if done { Said::Done } else { Said::NotDone };
            check.line = Some(number);
            let note: String = c.get(3).map_or("", |m| m.as_str()).trim().into();
            let note: String = note.chars().filter(|c| !unseen(*c)).collect();
            check.cut = note.chars().count() > MAX_NOTE;
            let note: String = note.chars().take(MAX_NOTE).collect();
            check.note = (!note.is_empty()).then_some(note);
        }
    }
}

fn template(list: &[&Built], whole: bool) -> String {
    let mut out = String::new();
    if whole {
        out.push_str("# Quality bar\n\n<!-- Tick a check when you have tried it, and say how behind a colon. Keep each id. -->\n");
    }
    let mut area = None;
    for b in list {
        if area != Some(b.area) {
            area = Some(b.area);
            out.push_str(&format!("\n## {:?}\n\n", b.area));
        }
        // the words stand in a comment, so that what is copied back counts no note
        out.push_str(&format!("<!-- {} -->\n- [ ] {}\n", b.text, b.id));
    }
    out
}

#[cfg(test)]
#[path = "quality_tests.rs"]
mod tests;
