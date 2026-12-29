//! The Feedback page (docs/specs/companion.md, section 18): the open GitHub issues of a project and notes that the owner pastes, to be
//! turned into items.
//!
//! Issues are asked for with one fixed `gh issue list`, only for the page, and are not kept. Pasted notes are one file in the app's data
//! folder. Nothing here writes into a project or to GitHub: a new item goes through Add items ([`crate::edit_items`]).
//!
//! The words are an outsider's, so they are data: shown as text, never followed, and for the owner's own window only. Nothing here goes into
//! a hand-off, a prompt, an MCP answer or an export. What is offered as an item is read back with the app's own readers first
//! ([`is_plain`]), and a title that says more to them than its words is left out.

use crate::ai_drafts::{self, lines, new_id};
use crate::handoff::iso_utc;
use crate::model::{Kind, State};
use crate::program_lead::unseen;
use crate::{depends, git, goals, guidance, marks, org, parse, queue, record, scan, settings};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const VERSION: u32 = 1;
/// The longest pasted note, and what is shown of an issue's text, in characters.
pub const MAX_TEXT: usize = 2000;
/// Pasted notes of one project, and of all together.
pub const MAX_NOTES: usize = 50;
pub const MAX_ALL: usize = 500;
/// More than the most that [`MAX_ALL`] notes can hold.
const MAX_BYTES: u64 = 8_000_000;
/// Issues shown. One more is asked for, to know whether there are more.
pub const MAX_ISSUES: usize = 50;
const MAX_TITLE: usize = 300;
/// The most of a title that goes into an item.
const MAX_ITEM: usize = 120;
const TIMEOUT_SECS: u64 = 20;
const MAX_ANSWER: u64 = 4_000_000;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct Note {
    id: String,
    /// The main folder of the repository, so that its worktrees share the notes.
    project: String,
    text: String,
    /// Seconds since 1970.
    created: i64,
}

#[derive(Serialize, Deserialize)]
struct Contents {
    v: u32,
    notes: Vec<Note>,
}

/// One piece of feedback, as the page shows it.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    /// The number of a GitHub issue. `None`: a pasted note.
    pub issue: Option<u32>,
    /// Empty for a note.
    pub title: String,
    pub text: String,
    /// The text goes on after what is shown.
    pub cut: bool,
    pub at: String,
    /// The new item, without a goal.
    pub item: String,
    pub words: Words,
}

/// What of the feedback's words the new item has.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Words {
    Kept,
    /// Without signs that can be part of what it says, such as the `#` of "C#".
    Signs,
    /// None: they would say more in an item than they should, or are too few, so it only names the feedback.
    Named,
}

/// A goal that an item can be marked with.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub id: String,
    pub text: String,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct Page {
    /// Newest first.
    pub notes: Vec<Entry>,
    /// Why the notes could not be read. The goals are there all the same, for the issues.
    pub unread: Option<String>,
    pub goals: Vec<Choice>,
}

#[derive(Serialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Issues {
    /// Newest first.
    pub list: Vec<Entry>,
    /// There are more than [`MAX_ISSUES`].
    pub more: bool,
    /// The repository has issues turned off.
    pub off: bool,
}

fn file(data_dir: &Path) -> PathBuf {
    data_dir.join("feedback.json")
}

/// Every note, in the order they were pasted. A file that cannot be read is an error: it is never written over.
fn all(data_dir: &Path) -> Result<Vec<Note>, String> {
    let Some(bytes) = ai_drafts::load(&file(data_dir), MAX_BYTES)? else {
        return Ok(vec![]);
    };
    match serde_json::from_slice::<Contents>(&bytes) {
        Ok(c) if c.v == VERSION => Ok(c.notes),
        Ok(_) => Err("the pasted feedback is from another version of the app".into()),
        Err(e) => Err(format!("the pasted feedback could not be read: {e}")),
    }
}

/// Change the notes in one step, also against another process.
fn change(
    data_dir: &Path,
    work: impl FnOnce(&mut Vec<Note>) -> Result<(), String>,
) -> Result<(), String> {
    let path = file(data_dir);
    record::locked(&path, || {
        let mut notes = all(data_dir)?;
        work(&mut notes)?;
        let contents = Contents { v: VERSION, notes };
        let bytes = serde_json::to_vec(&contents).map_err(|e| e.to_string())?;
        settings::replace_file(&path, &bytes)
    })
}

/// Text of more than one line as it is shown.
fn shown(s: &str) -> String {
    lines(&s.replace('\t', " "))
}

/// Keep what the owner pasted. The same text twice is kept once.
pub fn add(data_dir: &Path, project: &Path, text: &str, now: i64) -> Result<(), String> {
    let text = shown(text);
    if text.is_empty() {
        return Err("Paste the feedback first".into());
    }
    if text.chars().count() > MAX_TEXT {
        return Err(format!("A note has at most {MAX_TEXT} characters"));
    }
    let project = guidance::key(project);
    change(data_dir, |notes| {
        let own = || notes.iter().filter(|n| n.project == project);
        if own().any(|n| n.text == text) {
            return Ok(());
        }
        if own().count() >= MAX_NOTES {
            return Err(format!(
                "This project has {MAX_NOTES} pasted notes already. Remove some first"
            ));
        }
        if notes.len() >= MAX_ALL {
            return Err(format!(
                "There are {MAX_ALL} pasted notes in all projects already. Remove some first"
            ));
        }
        notes.push(Note {
            id: new_id(&text),
            project,
            text,
            created: now,
        });
        Ok(())
    })
}

pub fn remove(data_dir: &Path, project: &Path, id: &str) -> Result<(), String> {
    let project = guidance::key(project);
    change(data_dir, |notes| {
        notes.retain(|n| n.id != id || n.project != project);
        Ok(())
    })
}

/// The notes of one project, and the goals its files have now.
pub fn page(data_dir: &Path, project: &Path) -> Page {
    let (mut notes, unread) = match all(data_dir) {
        Ok(notes) => (notes, None),
        Err(e) => (vec![], Some(e)),
    };
    if !notes.is_empty() {
        let key = guidance::key(project);
        notes.retain(|n| n.project == key);
    }
    let entry = |n: Note| {
        let first = n.text.lines().next().unwrap_or_default();
        let name = format!("Pasted feedback {}", n.id.get(..4).unwrap_or_default());
        let (item, words) = item(first, "", &name);
        Entry {
            issue: None,
            title: String::new(),
            cut: false,
            at: iso_utc(n.created),
            item,
            words,
            id: n.id,
            text: n.text,
        }
    };
    let can = |id: &str| {
        let row = format!("An item (goal: {id})");
        marks::split_end(&row).1.goal.as_deref() == Some(id)
    };
    let goals = goals::read(project).into_iter().filter(|g| can(&g.id));
    Page {
        unread,
        notes: notes.into_iter().rev().map(entry).collect(),
        goals: goals
            .map(|g| Choice {
                id: g.id,
                text: g.text,
            })
            .collect(),
    }
}

/// The open issues of the repository that `origin` names on github.com. Uses the network, so only when the owner opens the page or asks,
/// and has GitHub lookups on.
pub fn issues(root: &Path, use_gh: bool) -> Result<Issues, String> {
    if !use_gh {
        return Err("“GitHub PRs” is off in Settings, so GitHub is not asked".into());
    }
    let repo = scan::origin_repo(root).ok_or("This project has no address on github.com")?;
    let gh = git::find_bin("gh").ok_or("The gh command was not found")?;
    ask(&gh, &repo)
}

fn ask(gh: &Path, repo: &str) -> Result<Issues, String> {
    let full = format!("github.com/{repo}");
    let limit = (MAX_ISSUES + 1).to_string();
    // the text is cut before it gets here: one more than is shown, to know that it goes on
    let cut = format!(
        "[.[] | {{number, title, createdAt, body: (.body // \"\")[:{}]}}]",
        MAX_TEXT + 1
    );
    let args = [
        "issue",
        "list",
        "--repo",
        &full,
        "--state",
        "open",
        "--limit",
        &limit,
        "--json",
        "number,title,createdAt,body",
        "--jq",
        &cut,
    ];
    let out = git::run_capture(gh, &std::env::temp_dir(), &args, TIMEOUT_SECS, MAX_ANSWER)
        .map_err(|_| "GitHub did not answer in time")?;
    if !out.success {
        if out.stderr.contains("disabled issues") {
            return Ok(Issues {
                off: true,
                ..Issues::default()
            });
        }
        // what gh prints can hold an address, so it is not shown
        return Err("GitHub did not give the issues. Check that gh is signed in and can see this repository".into());
    }
    if out.truncated {
        return Err("The issues are larger than the app reads".into());
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Issue {
        number: u32,
        title: String,
        created_at: String,
        body: String,
    }
    let read: Vec<Issue> =
        serde_json::from_str(&out.stdout).map_err(|_| "The answer of gh was not understood")?;
    let more = read.len() > MAX_ISSUES;
    let entry = |i: Issue| {
        let title: String = shown(&i.title.replace(['\r', '\n'], " "));
        let source = format!(" (issue {})", i.number);
        let (item, words) = item(&title, &source, &format!("GitHub issue {}", i.number));
        Entry {
            id: format!("issue {}", i.number),
            issue: Some(i.number),
            title: title.chars().take(MAX_TITLE).collect(),
            cut: i.body.chars().count() > MAX_TEXT,
            text: shown(&i.body.chars().take(MAX_TEXT).collect::<String>()),
            at: i.created_at,
            item,
            words,
        }
    };
    Ok(Issues {
        list: read.into_iter().take(MAX_ISSUES).map(entry).collect(),
        more,
        off: false,
    })
}

/// The new item for feedback with these words. `name` is for words that cannot be in it.
fn item(words: &str, source: &str, name: &str) -> (String, Words) {
    match plain(words) {
        Some(own) if is_plain(&format!("{own}{source}")) => {
            let kept = match loses_signs(words) {
                true => Words::Signs,
                false => Words::Kept,
            };
            (format!("{own}{source}"), kept)
        }
        _ => (name.to_string(), Words::Named),
    }
}

/// Whether [`plain`] takes a sign out of these words that can be part of what they say. Brackets, quotes and marks of Markdown around a word,
/// and a colon after one, say nothing by themselves.
fn loses_signs(words: &str) -> bool {
    let chars: Vec<char> = words.trim().chars().collect();
    let word = |at: Option<usize>| {
        at.and_then(|n| chars.get(n))
            .is_some_and(|c| c.is_alphanumeric())
    };
    let digit = |at: usize| chars.get(at).is_some_and(char::is_ascii_digit);
    let first = chars.iter().position(|c| c.is_alphanumeric());
    chars.iter().enumerate().any(|(n, c)| {
        let (before, after) = (word(n.checked_sub(1)), word(Some(n + 1)));
        match c {
            '#' | '$' | '&' | '/' | '<' | '=' | '>' | '@' | '\\' | '^' | '{' | '|' | '}' | '~' => {
                true
            }
            '.' => after && !(n > 0 && digit(n - 1) && digit(n + 1)),
            ':' | ';' => after,
            '_' | '*' => before && after,
            // at the start they are trimmed
            '-' | '+' | '!' | '%' | '?' => after && first.is_some_and(|f| n < f),
            _ => false,
        }
    })
}

/// The words of a title without anything that Markdown or a tracker row gives a meaning: no bracket, backtick, star, underscore, backslash,
/// pipe, colon, `#`, `@`, `<` or link, and an id such as `G1` in small letters. `None` when too little is left to name an item.
fn plain(title: &str) -> Option<String> {
    static ID: OnceLock<Regex> = OnceLock::new();
    let id = ID.get_or_init(|| Regex::new(r"[A-Z]{1,5}-?\d").unwrap());
    let chars: Vec<char> = title.chars().filter(|c| !unseen(*c)).collect();
    let digit = |at: Option<usize>| {
        at.and_then(|i| chars.get(i))
            .is_some_and(|c| c.is_ascii_digit())
    };
    let kept: String = chars
        .iter()
        .enumerate()
        .map(|(n, c)| match c {
            // "1.2" stays; the dot of an address or of a file does not
            '.' if digit(n.checked_sub(1)) && digit(Some(n + 1)) => '.',
            '\'' | '?' | '!' | '%' | '+' | '-' | ',' => *c,
            c if c.is_ascii_alphanumeric() => *c,
            c if c.is_ascii() || c.is_control() || c.is_whitespace() => ' ',
            c => *c,
        })
        .collect();
    let words: Vec<String> = kept
        .split_whitespace()
        .map(|w| match id.is_match(w) {
            true => w.to_lowercase(),
            false => w.to_string(),
        })
        .collect();
    let one = words.join(" ");
    let one = one.trim_start_matches(|c: char| c.is_ascii_punctuation() || c == ' ');
    let one = one.trim_end_matches(['\'', '-', ',', ' ']);
    let mut out: String = one.chars().take(MAX_ITEM).collect();
    if out.len() < one.len() {
        out.truncate(out.trim_end().len());
        out.push('…');
    }
    (out.chars().filter(|c| c.is_alphanumeric()).count() >= 3).then_some(out)
}

/// Whether a new row with this text and a goal is read as just that: work not started, tied to that goal alone, that waits for nothing, is
/// held by nothing, and has no id, priority, check or pull request.
pub(crate) fn is_plain(text: &str) -> bool {
    let row = format!("- [ ] {text} (goal: G1)");
    let role = parse::file_role("ROADMAP.md").expect("a roadmap is a tracker");
    let read = parse::parse_markdown("ROADMAP.md", &row, &role);
    let [it] = &read[..] else {
        return false;
    };
    let only_goal = marks::Marks {
        goal: Some("G1".into()),
        ..Default::default()
    };
    it.text == text
        && it.kind == Kind::Checkbox
        && it.state == State::Todo
        && it.source.marks == only_goal
        && it.refs.is_empty()
        && it.row_id.is_none()
        && it.done_when.is_none()
        && !queue::stops(text)
        && org::priority_of(text).is_none()
        && goals::ids_in(text).is_empty()
        && depends::own_and_named(text).0 == text
        && depends::in_other_projects(it).is_empty()
}

#[cfg(test)]
#[path = "feedback_tests.rs"]
mod tests;
