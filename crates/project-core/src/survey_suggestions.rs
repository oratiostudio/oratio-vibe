//! Answers that a connected AI tool suggests for the survey of a project that is under way (docs/specs/guided-start.md, section 7).
//!
//! The MCP server may write them only while the owner's switch for it is on: one file in the app's data folder. A suggestion is not an
//! answer. Nothing that reads the survey reads this file, so it counts as nothing until the owner confirms it in the window, where every
//! suggestion and its reason are shown first and one click confirms those shown ([`confirm`]).
//!
//! All text comes from an AI, so it is data: cleaned, capped in length, shown as text and never run.

use crate::ai_drafts::{self, lines};
use crate::landed::slug_of;
use crate::spot::clean_note;
use crate::survey::{self, Answer, Survey};
use crate::{guidance, record, settings, Project};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const VERSION: u32 = 1;
/// The most projects with suggestions; each holds at most one suggestion for each question.
pub const MAX_PROJECTS: usize = 100;
/// The most characters of the reason.
pub const MAX_WHY: usize = 300;
const MAX_BYTES: u64 = 4_000_000;

const OFF: &str = "The owner has not allowed AI tools to suggest survey answers. They can turn it on in Oratio Vibe: a project's Safety tab, under Readiness. Tell them, and go on without it until they have.";
const CLOSED: &str = "This repository's text is withheld, so no answer can be suggested for it. The owner can turn on \"share private items\" for it in the app";
const HOW: &str = "Saved as a suggestion. It answers nothing: the owner sees it with your reason on the project's Safety tab under Readiness and confirms or changes it there. Suggest only what the project's files show, and leave decisions and what you cannot tell to the owner.";

/// What `suggest_answer` was given for a listed project.
#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct New {
    pub project: String,
    pub question: String,
    pub choice: Option<String>,
    pub text: Option<String>,
    #[serde(default)]
    pub names: Vec<String>,
    /// What in the project shows it.
    pub why: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct Stored {
    choice: Option<String>,
    text: Option<String>,
    #[serde(default)]
    names: Vec<String>,
    why: String,
}

/// One suggestion that waits for the owner.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Waiting {
    pub question: String,
    pub choice: Option<String>,
    pub text: Option<String>,
    #[serde(default)]
    pub names: Vec<String>,
    pub why: String,
}

#[derive(Serialize, Deserialize)]
struct Held {
    /// The folder, as [`guidance::key`] names it.
    project: String,
    /// Its GitHub repository then: a folder can hold another one later.
    repo: Option<String>,
    answers: BTreeMap<String, Stored>,
}

#[derive(Serialize, Deserialize)]
struct Contents {
    v: u32,
    projects: Vec<Held>,
}

fn file(data_dir: &Path) -> PathBuf {
    data_dir.join("survey-suggestions.json")
}

fn switch_file(data_dir: &Path) -> PathBuf {
    data_dir.join("survey-suggestions-allowed.json")
}

/// Whether the owner allows it. Missing, unreadable or malformed means no.
pub fn allowed(data_dir: &Path) -> bool {
    ai_drafts::is_on(&switch_file(data_dir))
}

/// Only for the window.
pub fn allow(data_dir: &Path, on: bool) -> Result<(), String> {
    ai_drafts::turn(&switch_file(data_dir), on)
}

fn all(data_dir: &Path) -> Result<Vec<Held>, String> {
    let Some(bytes) = ai_drafts::load(&file(data_dir), MAX_BYTES)? else {
        return Ok(vec![]);
    };
    match serde_json::from_slice::<Contents>(&bytes) {
        Ok(c) if c.v == VERSION => Ok(c.projects),
        Ok(_) => Err("the suggestions are from another version of the app".into()),
        Err(e) => Err(format!("the suggestions could not be read: {e}")),
    }
}

/// The owner's answers with the suggestions for what has none, to see which questions follow.
fn as_survey(owner: &Survey, held: &BTreeMap<String, Stored>) -> Survey {
    let mut s = owner.clone();
    for (q, a) in held {
        s.answers.entry(q.clone()).or_insert_with(|| Answer {
            choice: a.choice.clone(),
            text: a.text.clone(),
            names: a.names.clone(),
            suggested: true,
            at: String::new(),
        });
    }
    s
}

/// `suggest_answer` for a project of the scan whose share switch was applied. A later suggestion takes the place of the earlier one.
pub fn suggest(data_dir: &Path, p: &Project, new: &New) -> Result<Value, String> {
    if !allowed(data_dir) {
        return Err(OFF.into());
    }
    if p.remote_only {
        return Err("This repository is not checked out on this computer".into());
    }
    let key = guidance::open_repository(p, data_dir).ok_or(CLOSED)?;
    let q = new.question.as_str();
    let why = new.why.as_deref().unwrap_or_default();
    let why = ai_drafts::line(why, "why (what in the project shows it)", MAX_WHY)?;
    let own = new.text.as_deref().map(lines);
    let names: Vec<String> = new.names.iter().map(|n| lines(n)).collect();
    let (text, names) = survey::checked(q, new.choice.as_deref(), own.as_deref(), &names)?;
    let stored = Stored {
        choice: new.choice.clone(),
        text: text.map(|t| clean_note(&t)),
        names,
        why,
    };
    let owner = survey::read(data_dir, p)?;
    if owner.answers.contains_key(q) {
        return Err("The owner has answered this question. Do not suggest another answer".into());
    }
    let repo = slug_of(p);
    let path = file(data_dir);
    record::locked(&path, || {
        let mut projects = all(data_dir)?;
        let at = projects.iter().position(|h| h.project == key);
        let mut answers = at
            .map(|i| &projects[i])
            .filter(|h| h.repo == repo)
            .map(|h| h.answers.clone())
            .unwrap_or_default();
        if !as_survey(&owner, &answers).asked_now(q) {
            return Err("this question is not asked with the answers so far".into());
        }
        answers.insert(q.into(), stored);
        let open = as_survey(&owner, &answers).open_now();
        let held = Held {
            project: key.clone(),
            repo,
            answers,
        };
        match at {
            Some(i) => projects[i] = held,
            None if projects.len() >= MAX_PROJECTS => {
                return Err("too many projects have suggestions waiting".into())
            }
            None => projects.push(held),
        }
        let contents = Contents {
            v: VERSION,
            projects,
        };
        let bytes = serde_json::to_vec(&contents).map_err(|e| e.to_string())?;
        settings::replace_file(&path, &bytes)?;
        Ok(json!({ "project": p.name, "question": q, "open": open, "note": HOW }))
    })
}

/// The suggestions that wait, in the order of the questions: for those the owner has not answered and that are asked.
pub fn waiting(data_dir: &Path, p: &Project) -> Result<Vec<Waiting>, String> {
    let projects = all(data_dir)?;
    if projects.is_empty() {
        return Ok(vec![]);
    }
    let key = guidance::key(Path::new(&p.path));
    let repo = slug_of(p);
    let Some(held) = projects
        .into_iter()
        .find(|h| h.project == key && h.repo == repo)
    else {
        return Ok(vec![]);
    };
    let owner = survey::read(data_dir, p)?;
    let both = as_survey(&owner, &held.answers);
    Ok(survey::questions()
        .iter()
        .filter(|q| !owner.answers.contains_key(&q.id) && both.asked_now(&q.id))
        .filter_map(|q| {
            let s = held.answers.get(&q.id)?;
            // anyone can edit the file
            let text = s.text.as_deref();
            survey::checked(&q.id, s.choice.as_deref(), text, &s.names).ok()?;
            Some(Waiting {
                question: q.id.clone(),
                choice: s.choice.clone(),
                text: s.text.clone(),
                names: s.names.clone(),
                why: s.why.clone(),
            })
        })
        .collect())
}

/// Drop what was confirmed, so that a project with nothing waiting takes no place.
fn forget(data_dir: &Path, p: &Project, confirmed: &[Waiting]) -> Result<(), String> {
    let key = guidance::key(Path::new(&p.path));
    let path = file(data_dir);
    record::locked(&path, || {
        let mut projects = all(data_dir)?;
        for h in projects.iter_mut().filter(|h| h.project == key) {
            for c in confirmed {
                h.answers.remove(&c.question);
            }
        }
        projects.retain(|h| !h.answers.is_empty());
        let contents = Contents {
            v: VERSION,
            projects,
        };
        let bytes = serde_json::to_vec(&contents).map_err(|e| e.to_string())?;
        settings::replace_file(&path, &bytes)
    })
}

/// Confirm, on the owner's one click, the suggestions that the window showed. Refused when one of them has changed since.
pub fn confirm(
    data_dir: &Path,
    p: &Project,
    shown: &[Waiting],
    now: i64,
) -> Result<Survey, String> {
    let current = waiting(data_dir, p)?;
    if shown.is_empty() || !shown.iter().all(|s| current.contains(s)) {
        return Err(
            "the suggestions have changed since they were shown. Look at them again".into(),
        );
    }
    let mut out = survey::read(data_dir, p)?;
    // in the order of the questions, so that what one depends on is answered first
    for s in current.iter().filter(|c| shown.contains(c)) {
        out = survey::confirm(
            data_dir,
            p,
            &s.question,
            s.choice.as_deref(),
            s.text.as_deref(),
            &s.names,
            true,
            now,
        )?;
    }
    forget(data_dir, p, shown)?;
    Ok(out)
}

#[cfg(test)]
#[path = "survey_suggestions_tests.rs"]
mod tests;
