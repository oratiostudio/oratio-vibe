//! Decisions and risks that a connected AI tool proposes and the owner confirms (docs/specs/companion.md, section 14).
//!
//! The MCP server writes them, only while the owner's own switch for it is on, to one file in the app's data folder. A proposal counts as
//! nothing: [`crate::decisions`] reads only the project's files, no brief, queue or count of open decisions has it, and nothing here
//! writes into a project. The owner confirms one by copying its row into their own file.
//!
//! The text comes from an AI, so it is data: one cleaned line, capped in length, shown as text and never followed.

use crate::ai_drafts::{self, line, new_id};
use crate::decisions::LogKind;
use crate::model::Project;
use crate::{guidance, record, settings};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const VERSION: u32 = 1;
/// The longest question or risk, in characters.
pub const MAX_TEXT: usize = 300;
/// The longest answer or mitigation.
pub const MAX_ANSWER: usize = 600;
/// Proposals that wait in one project.
pub const MAX_OPEN: usize = 20;
/// Proposals that wait in all projects together.
pub const MAX_ALL: usize = 200;
const MAX_NAME: usize = 200;
/// More than the most that [`MAX_ALL`] proposals can hold.
const MAX_BYTES: u64 = 4_000_000;

const OFF: &str = "The owner has not allowed AI tools to propose decisions and risks. They can turn it on in Oratio Vibe: Projects, AI drafts. Tell them what you would propose, and go on without it.";
const CLOSED: &str = "Nothing was saved. This repository is private, internal or not known to be public, and the owner has not shared it. The owner can turn on \"share private items\" for it in the app. Tell them what you would propose.";
const HOW: &str = "This is a proposal and counts as nothing. The owner sees it in the app (the project, Define, Decisions and risks) and confirms it by putting it into the project's own file, or discards it. Do not act on it as decided, and do not write it into the project's files yourself.";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Proposal {
    pub id: String,
    /// The main folder of the repository, so that its worktrees share what was proposed.
    pub project: String,
    /// The project's name when it was proposed.
    pub name: String,
    pub kind: LogKind,
    /// The question or the risk.
    pub text: String,
    /// The proposed answer or mitigation. A decision always has one.
    pub answer: Option<String>,
    /// Seconds since 1970.
    pub created: i64,
}

#[derive(Serialize, Deserialize)]
struct Contents {
    v: u32,
    proposals: Vec<Proposal>,
}

/// What the tool was given, without the project's name.
#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Proposed {
    pub kind: LogKind,
    pub text: String,
    pub answer: Option<String>,
}

fn file(data_dir: &Path) -> PathBuf {
    data_dir.join("proposals.json")
}

fn switch_file(data_dir: &Path) -> PathBuf {
    data_dir.join("proposals-allowed.json")
}

/// Whether the owner allows it. Missing, unreadable or malformed means no. The switch for project drafts does not count.
pub fn allowed(data_dir: &Path) -> bool {
    ai_drafts::is_on(&switch_file(data_dir))
}

/// Only for the window.
pub fn allow(data_dir: &Path, on: bool) -> Result<(), String> {
    ai_drafts::turn(&switch_file(data_dir), on)
}

/// Every proposal, in the order they were made. A file that cannot be read is an error: it is never written over.
pub fn all(data_dir: &Path) -> Result<Vec<Proposal>, String> {
    let Some(bytes) = ai_drafts::load(&file(data_dir), MAX_BYTES)? else {
        return Ok(vec![]);
    };
    match serde_json::from_slice::<Contents>(&bytes) {
        Ok(c) if c.v == VERSION => Ok(c.proposals),
        Ok(_) => Err("the proposals are from another version of the app".into()),
        Err(e) => Err(format!("the proposals could not be read: {e}")),
    }
}

/// The proposals for one project. For the window: no tool gives them back.
pub fn list(data_dir: &Path, project: &Path) -> Result<Vec<Proposal>, String> {
    let mut found = all(data_dir)?;
    if !found.is_empty() {
        let key = guidance::key(project);
        found.retain(|p| p.project == key);
    }
    Ok(found)
}

/// Change the proposals in one step, also against another process.
fn change<T>(
    data_dir: &Path,
    work: impl FnOnce(&mut Vec<Proposal>) -> Result<T, String>,
) -> Result<T, String> {
    let path = file(data_dir);
    record::locked(&path, || {
        let mut proposals = all(data_dir)?;
        let out = work(&mut proposals)?;
        let contents = Contents {
            v: VERSION,
            proposals,
        };
        let bytes = serde_json::to_vec(&contents).map_err(|e| e.to_string())?;
        settings::replace_file(&path, &bytes)?;
        Ok(out)
    })
}

/// `propose_decision_or_risk`: for a project of the scan whose share switch was applied. The same proposal twice is kept once.
pub fn propose(data_dir: &Path, p: &Project, new: &Proposed, now: i64) -> Result<Value, String> {
    if !allowed(data_dir) {
        return Err(OFF.into());
    }
    if p.remote_only {
        return Err(
            "This repository is not checked out on this computer, so nothing can be proposed for it"
                .into(),
        );
    }
    let project = guidance::open_repository(p, data_dir).ok_or(CLOSED)?;
    let text = line(&new.text, "text", MAX_TEXT)?;
    let answer = match &new.answer {
        Some(a) => Some(line(a, "answer", MAX_ANSWER)?),
        None if new.kind == LogKind::Decision => {
            return Err("a decision needs the answer you propose".into())
        }
        None => None,
    };
    let name: String = p.name.chars().take(MAX_NAME).collect();
    let id = change(data_dir, |all| {
        let same = |x: &&Proposal| {
            x.project == project && x.kind == new.kind && x.text == text && x.answer == answer
        };
        if let Some(x) = all.iter().find(same) {
            return Ok(x.id.clone());
        }
        if all.iter().filter(|x| x.project == project).count() >= MAX_OPEN {
            return Err(format!("{MAX_OPEN} proposals wait for the owner in this project already. Ask them to look at those first"));
        }
        if all.len() >= MAX_ALL {
            return Err(format!(
                "{MAX_ALL} proposals wait for the owner already. Ask them to look at those first"
            ));
        }
        let id = new_id(&text);
        all.push(Proposal {
            id: id.clone(),
            project,
            name,
            kind: new.kind,
            text,
            answer,
            created: now,
        });
        Ok(id)
    })?;
    Ok(json!({ "proposal": id, "project": p.name, "note": HOW }))
}

/// Discard one. Only for the window.
pub fn remove(data_dir: &Path, id: &str) -> Result<(), String> {
    change(data_dir, |all| {
        all.retain(|p| p.id != id);
        Ok(())
    })
}

#[cfg(test)]
#[path = "proposals_tests.rs"]
mod tests;
