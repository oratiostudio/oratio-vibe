//! Projects that a connected AI tool drafts and the owner confirms (docs/specs/guided-start.md, section 7).
//!
//! The one thing the MCP server may write, and only while the owner's switch is on: one file in the app's data folder. A draft holds
//! suggestions. Nothing here answers a question of the survey, accepts the notice or creates a file of a project: the window does that, on
//! the owner's click, through [`crate::survey`] and `project_files`.
//!
//! All text comes from an AI, so it is data: cleaned, capped in length, shown as text and never run. A draft names no folder. The owner
//! picks it, and the app notes it here once the files are created.

use crate::handoff::sanitize;
use crate::program_lead::unseen;
use crate::project_draft::{GoalText, MAX_GOALS, MAX_LINE, MAX_NAME, MAX_TEXT};
use crate::readiness::NeedState;
use crate::spot::clean_note;
use crate::survey::{self, Answer, Survey};
use crate::{record, settings, share, Project};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::io::Read;
use std::path::{Path, PathBuf};

const VERSION: u32 = 1;
pub const MAX_DRAFTS: usize = 20;
pub const MAX_ITEMS: usize = 200;
/// More than the most that 20 full drafts can hold.
const MAX_BYTES: u64 = 16_000_000;
const TEXTS: [&str; 3] = ["purpose", "users", "notFor"];
const GOALS: &str = "goals";

const OFF: &str = "The owner has not allowed AI tools to draft projects. They can turn it on in Oratio Vibe: Projects, AI drafts. Tell them, and go on without a draft until they have.";
const HOW: &str = "This is a draft of suggestions. Nothing is decided: the owner sees each one in the app (Projects, AI drafts) and confirms or changes it there. Ask the owner in your own chat before you suggest an answer, and never say that something is decided because it is in a draft. get_project_needs without a name gives the questions with their choices. \"openTexts\" are suggested with suggest_answer too: purpose, users and notFor take text, and goals takes a list of goals, each with the check that shows it works.";

/// What a connected tool suggests for one question of the survey.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Suggested {
    pub choice: Option<String>,
    pub text: Option<String>,
    #[serde(default)]
    pub names: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Idea {
    pub id: String,
    pub name: String,
    /// Seconds since 1970.
    pub created: i64,
    pub updated: i64,
    /// By question of the survey.
    pub answers: BTreeMap<String, Suggested>,
    /// `purpose`, `users` and `notFor`.
    pub texts: BTreeMap<String, String>,
    pub goals: Vec<GoalText>,
    pub items: Vec<String>,
    /// The folder of the project that the owner created from it.
    pub project: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Contents {
    v: u32,
    drafts: Vec<Idea>,
}

#[derive(Serialize, Deserialize)]
struct Switch {
    v: u32,
    on: bool,
}

fn file(data_dir: &Path) -> PathBuf {
    data_dir.join("project-drafts.json")
}

fn switch_file(data_dir: &Path) -> PathBuf {
    data_dir.join("project-drafts-allowed.json")
}

fn load(path: &Path, most: u64) -> Result<Option<Vec<u8>>, String> {
    match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        _ => {}
    }
    let mut bytes = vec![];
    let from = record::open(path, OpenOptions::new().read(true))?;
    let read = from.take(most + 1).read_to_end(&mut bytes);
    read.map_err(|e| format!("{}: {e}", path.display()))?;
    if bytes.len() as u64 > most {
        return Err(format!("{} is larger than the app reads", path.display()));
    }
    Ok(Some(bytes))
}

/// Whether the owner allows it. Missing, unreadable or malformed means no.
pub fn allowed(data_dir: &Path) -> bool {
    let saved = load(&switch_file(data_dir), 1000).ok().flatten();
    saved
        .and_then(|b| serde_json::from_slice::<Switch>(&b).ok())
        .is_some_and(|s| s.v == VERSION && s.on)
}

/// Only for the window.
pub fn allow(data_dir: &Path, on: bool) -> Result<(), String> {
    let bytes = serde_json::to_vec(&Switch { v: VERSION, on }).map_err(|e| e.to_string())?;
    settings::replace_file(&switch_file(data_dir), &bytes)
}

/// Every draft, in the order they were started. A file that cannot be read is an error: it is never written over.
pub fn list(data_dir: &Path) -> Result<Vec<Idea>, String> {
    let Some(bytes) = load(&file(data_dir), MAX_BYTES)? else {
        return Ok(vec![]);
    };
    match serde_json::from_slice::<Contents>(&bytes) {
        Ok(c) if c.v == VERSION => Ok(c.drafts),
        Ok(_) => Err("the drafts are from another version of the app".into()),
        Err(e) => Err(format!("the drafts could not be read: {e}")),
    }
}

/// Change the drafts in one step, also against another process.
fn change<T>(
    data_dir: &Path,
    work: impl FnOnce(&mut Vec<Idea>) -> Result<T, String>,
) -> Result<T, String> {
    let path = file(data_dir);
    record::locked(&path, || {
        let mut drafts = list(data_dir)?;
        let out = work(&mut drafts)?;
        let all = Contents { v: VERSION, drafts };
        let bytes = serde_json::to_vec(&all).map_err(|e| e.to_string())?;
        settings::replace_file(&path, &bytes)?;
        Ok(out)
    })
}

fn find<'a>(all: &'a mut [Idea], id: &str) -> Result<&'a mut Idea, String> {
    all.iter_mut().find(|d| d.id == id).ok_or_else(|| {
        "There is no such draft. The owner may have deleted it. draft_project starts one".into()
    })
}

/// Text from an AI without what the owner could not see or could miss, as it would go into their files unnoticed: characters that show
/// nothing, and gaps of more than one empty line, which push what follows out of view.
fn visible(s: &str) -> String {
    let seen: String = s.chars().filter(|c| !unseen(*c)).collect();
    let mut out: Vec<&str> = vec![];
    for l in seen.trim().lines().map(str::trim_end) {
        if !l.is_empty() || out.last().is_some_and(|b| !b.is_empty()) {
            out.push(l);
        }
    }
    out.join("\n")
}

/// One line of text from an AI.
fn line(s: &str, what: &str, most: usize) -> Result<String, String> {
    let s = crate::pull_view::plain_text(&sanitize(&visible(s))).replace("<!--", "< !--");
    sized(s, what, most)
}

fn sized(s: String, what: &str, most: usize) -> Result<String, String> {
    if s.is_empty() {
        return Err(format!("{what} is empty"));
    }
    if s.chars().count() > most {
        return Err(format!("{what} is longer than {most} characters"));
    }
    Ok(s)
}

/// Some lines of text from an AI.
fn prose(s: &str, what: &str) -> Result<String, String> {
    let s = visible(s);
    let lines = s.lines().map(crate::pull_view::plain_text);
    sized(lines.collect::<Vec<_>>().join("\n"), what, MAX_TEXT)
}

fn new_id(name: &str) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let hash = Sha256::digest(format!("{nanos} {} {name}", std::process::id()));
    hash.iter().take(6).map(|b| format!("{b:02x}")).collect()
}

fn checked_switch(data_dir: &Path) -> Result<(), String> {
    if allowed(data_dir) {
        Ok(())
    } else {
        Err(OFF.into())
    }
}

/// `draft_project`: a new draft, or the one that already has this name.
pub fn start(data_dir: &Path, name: &str, now: i64) -> Result<Value, String> {
    checked_switch(data_dir)?;
    let name = line(name, "the name", MAX_NAME)?;
    let same = |d: &Idea| d.project.is_none() && d.name.to_lowercase() == name.to_lowercase();
    if let Some(d) = list(data_dir)?.iter().find(|d| same(d)) {
        return Ok(told(d));
    }
    change(data_dir, |all| {
        if let Some(d) = all.iter().find(|d| same(d)) {
            return Ok(told(d));
        }
        if all.len() >= MAX_DRAFTS {
            return Err(format!(
                "There are {MAX_DRAFTS} drafts already. Ask the owner to delete some in the app: Projects, AI drafts"
            ));
        }
        let d = Idea {
            id: new_id(&name),
            name: name.clone(),
            created: now,
            updated: now,
            answers: BTreeMap::new(),
            texts: BTreeMap::new(),
            goals: vec![],
            items: vec![],
            project: None,
        };
        let out = told(&d);
        all.push(d);
        Ok(out)
    })
}

/// What `suggest_answer` was given.
#[derive(Deserialize, Default, Debug)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Suggestion {
    pub draft: String,
    pub question: String,
    pub choice: Option<String>,
    pub text: Option<String>,
    #[serde(default)]
    pub names: Vec<String>,
    #[serde(default)]
    pub goals: Vec<GoalText>,
}

/// `suggest_answer`. A later suggestion takes the place of the earlier one.
pub fn suggest(data_dir: &Path, s: &Suggestion, now: i64) -> Result<Value, String> {
    checked_switch(data_dir)?;
    enum Part {
        Text(String),
        Goals(Vec<GoalText>),
        Answer(Suggested),
    }
    let q = s.question.as_str();
    let part = if TEXTS.contains(&q) {
        match (&s.text, &s.choice) {
            (Some(t), None) if s.names.is_empty() && s.goals.is_empty() => {
                Part::Text(prose(t, "the text")?)
            }
            _ => return Err(format!("{q} takes text and nothing else")),
        }
    } else if q == GOALS {
        if s.text.is_some() || s.choice.is_some() || !s.names.is_empty() {
            return Err("goals takes goals and nothing else".into());
        }
        if s.goals.is_empty() || s.goals.len() > MAX_GOALS {
            return Err(format!("give 1 to {MAX_GOALS} goals"));
        }
        let goals = s.goals.iter().map(|g| {
            Ok(GoalText {
                text: line(&g.text, "a goal", MAX_LINE)?,
                check: line(&g.check, "the check of a goal", MAX_LINE)?,
            })
        });
        Part::Goals(goals.collect::<Result<_, String>>()?)
    } else {
        if !s.goals.is_empty() {
            return Err("goals belong to the question goals".into());
        }
        let own = s.text.as_deref().map(visible);
        let names: Vec<String> = s.names.iter().map(|n| visible(n)).collect();
        let (text, names) = survey::checked(q, s.choice.as_deref(), own.as_deref(), &names)?;
        Part::Answer(Suggested {
            choice: s.choice.clone(),
            text: text.map(|t| clean_note(&t)),
            names,
        })
    };
    change(data_dir, |all| {
        let d = find(all, &s.draft)?;
        if d.project.is_some() {
            return Err("The owner has created this project, so its answers are given in the app. suggest_items is what is left here".into());
        }
        match part {
            Part::Text(t) => {
                d.texts.insert(q.into(), t);
            }
            Part::Goals(g) => d.goals = g,
            Part::Answer(a) => {
                if !as_survey(d).asked_now(q) {
                    return Err(
                        "this question is not asked with the answers suggested so far".into(),
                    );
                }
                d.answers.insert(q.into(), a);
            }
        }
        d.updated = now;
        Ok(told(d))
    })
}

/// `suggest_items`: work for a project that the owner created from the draft. Refused, with what is missing, until every required need
/// is met.
pub fn suggest_items(
    data_dir: &Path,
    id: &str,
    items: &[String],
    projects: &[Project],
    now: i64,
) -> Result<Value, String> {
    checked_switch(data_dir)?;
    let mut drafts = list(data_dir)?;
    let d = find(&mut drafts, id)?;
    let Some(path) = d.project.clone() else {
        let left = told(d);
        return Err(format!(
            "Work items come last. The owner has not created the project from this draft yet. Not suggested yet: {}",
            left["open"].as_array().into_iter().chain(left["openTexts"].as_array()).flatten()
                .filter_map(Value::as_str).collect::<Vec<_>>().join(", ")
        ));
    };
    let real = std::fs::canonicalize(&path).ok();
    let is = |p: &&Project| real.is_some() && std::fs::canonicalize(&p.path).ok() == real;
    let p = projects.iter().find(is).ok_or(
        "The project that was created from this draft is not in the folder this server reads",
    )?;
    let unchecked = ready(p)?;
    if items.is_empty() {
        return Err("give at least one item".into());
    }
    let items: Vec<String> = items
        .iter()
        .map(|i| line(open_box(i), "an item", MAX_LINE))
        .collect::<Result<_, _>>()?;
    change(data_dir, |all| {
        let d = find(all, id)?;
        if d.project.as_ref() != Some(&path) {
            return Err("The draft changed meanwhile. Try again".into());
        }
        let mut added = 0;
        for i in items {
            if d.items.contains(&i) {
                continue;
            }
            if d.items.len() >= MAX_ITEMS {
                return Err(format!(
                    "a draft holds at most {MAX_ITEMS} items, so none of these were saved"
                ));
            }
            d.items.push(i);
            added += 1;
        }
        d.updated = now;
        let mut out = json!({ "draft": d.id, "added": added, "items": d.items.len(),
            "note": "These are suggestions. They are in no roadmap yet: the owner sees them in the app (Projects, AI drafts) and decides." });
        if unchecked {
            out["protected"] = json!("GitHub was not asked whether the default branch is protected. The app's Readiness page can ask.");
        }
        Ok(out)
    })
}

/// An item without the list mark or box that an AI may put before it.
fn open_box(s: &str) -> &str {
    let s = s.trim();
    let marked = s.strip_prefix("- ").or_else(|| s.strip_prefix("* "));
    let s = marked.unwrap_or(s).trim_start();
    s.strip_prefix("[ ] ").unwrap_or(s)
}

/// Refused while a required need is not met. `true` when only GitHub could say whether the default branch is protected, which this server
/// does not ask.
fn ready(p: &Project) -> Result<bool, String> {
    if !share::text_open(p) {
        return Err("This repository's text is withheld, so nothing can be said about what it still needs, and no item can be suggested. The owner can turn on \"share private items\" for it in the app".into());
    }
    if p.readiness.is_empty() {
        return Err("This project is not checked out, so its files could not be looked at".into());
    }
    let mut unchecked = false;
    let mut left = vec![];
    for n in &p.readiness {
        let state = match n.state {
            NeedState::Missing => "missing",
            NeedState::NotChecked if n.id == "protected" => {
                unchecked = true;
                continue;
            }
            NeedState::NotChecked => "not checked",
            _ => continue,
        };
        if crate::readiness::can_set_aside(&n.id) {
            continue;
        }
        let ask = crate::readiness::ask_of(&n.id).unwrap_or(&n.id);
        left.push(format!("{ask} ({state})"));
    }
    if left.is_empty() {
        return Ok(unchecked);
    }
    Err(format!(
        "Work items come last. What this project still needs: {}. get_project_needs with its name says more. The owner puts it right in the app, on the project's Safety tab under Readiness",
        left.join(" ")
    ))
}

/// The suggestions as if they were answers, to see which questions follow from them.
fn as_survey(d: &Idea) -> Survey {
    let answer = |s: &Suggested| Answer {
        choice: s.choice.clone(),
        text: s.text.clone(),
        names: s.names.clone(),
        suggested: true,
        at: String::new(),
    };
    Survey {
        answers: d
            .answers
            .iter()
            .map(|(q, s)| (q.clone(), answer(s)))
            .collect(),
        ..Survey::default()
    }
}

/// What the tool that writes a draft is told about it. Whether the project was created shows in what the tools refuse; which
/// suggestions the owner took or changed is never told.
fn told(d: &Idea) -> Value {
    let mut texts: Vec<&str> = TEXTS
        .into_iter()
        .filter(|t| !d.texts.contains_key(*t))
        .collect();
    if d.goals.is_empty() {
        texts.push(GOALS);
    }
    json!({ "draft": d.id, "name": d.name, "open": as_survey(d).open_now(), "openTexts": texts, "note": HOW })
}

/// Note the folder of the project that the owner created from a draft. Only for the window.
pub fn link(data_dir: &Path, id: &str, project: &str, now: i64) -> Result<(), String> {
    change(data_dir, |all| {
        let d = find(all, id)?;
        d.project = Some(project.into());
        d.updated = now;
        Ok(())
    })
}

/// Only for the window.
pub fn remove(data_dir: &Path, id: &str) -> Result<(), String> {
    change(data_dir, |all| {
        all.retain(|d| d.id != id);
        Ok(())
    })
}

#[cfg(test)]
#[path = "ai_drafts_tests.rs"]
mod tests;
