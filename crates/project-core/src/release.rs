//! What the Release page (docs/specs/companion.md, section 16) reads of its own: how to roll back, from the project's `ROLLBACK.md`. The rest
//! of the page is made of what the scan and the other pages read. Read-only, and for the owner's own window: nothing here goes into a
//! hand-off, a prompt, an MCP answer or an export. The app releases and rolls back nothing.

use crate::discovery::{file, Unread};
use crate::program_lead::unseen;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// The places the file is looked for, the first that is there is read.
pub const FILES: [&str; 2] = ["ROLLBACK.md", "docs/ROLLBACK.md"];
/// The most that is shown, in lines and characters.
const MAX_LINES: usize = 100;
const MAX_CHARS: usize = 4000;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Rollback {
    /// `None`: the project has no such file.
    pub file: Option<String>,
    pub unread: Option<Unread>,
    /// What the file says, as written; `None` when it says nothing.
    pub text: Option<String>,
    /// The file says more.
    pub cut: bool,
    /// What to copy when the project has nothing written; empty otherwise.
    pub template: String,
}

/// How to roll back, as the files of a checked-out project say now.
pub fn read(root: &Path) -> Rollback {
    let mut page = Rollback::default();
    for rel in FILES {
        match file(root, rel) {
            Ok(None) => continue,
            Ok(Some(text)) => show(&mut page, &text),
            Err(e) => page.unread = Some(e),
        }
        page.file = Some(rel.into());
        break;
    }
    if page.text.is_none() && page.unread.is_none() {
        page.template = include_str!("rollback_template.md").into();
    }
    page
}

/// Code blocks and comments are shown too: the commands to run are often in one.
fn show(page: &mut Rollback, md: &str) {
    let md = md.trim_start_matches('\u{feff}').trim_end();
    let mut lines = md.lines().skip_while(|l| l.trim().is_empty());
    let first: Vec<String> = lines
        .by_ref()
        .take(MAX_LINES)
        .map(|l| {
            l.replace('\t', "    ")
                .chars()
                .filter(|c| !unseen(*c))
                .collect()
        })
        .collect();
    let text = first.join("\n");
    page.cut = lines.next().is_some() || text.chars().count() > MAX_CHARS;
    let text: String = text.chars().take(MAX_CHARS).collect();
    page.text = (!text.trim().is_empty()).then_some(text);
}

#[cfg(test)]
#[path = "release_tests.rs"]
mod tests;
