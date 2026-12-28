//! Plans one change to one tracker file (docs/specs/managed-program.md, section 6.5): the state or priority of an item, the answer to an open
//! decision, or new items; and in [`words`] the text and check of an item or a goal and what the product will not do. Text only: nothing here writes. The window shows the plan, and `project_files` in the app writes it on
//! the owner's click, if the file is still the one the plan was made from.
//!
//! Each plan is checked before it is shown: the file is read again as it would be, and every other row has to say what it said before. A row
//! this cannot change without guessing is refused with the reason.

use crate::decisions::{self, Columns, LogEntry, LogKind, LogState};
use crate::depends::Named;
use crate::handoff::iso_utc;
use crate::landed::slug_of;
use crate::model::{Item, Kind};
use crate::org::priority_of;
use crate::parse::{self, clean, norm, split_row, status_cell, status_col, status_state, FileRole};
use crate::planning;
use crate::program_lead::unseen;
use crate::pull_view::plain_text;
use crate::readiness::{holding, Need};
use crate::record::{self, Event, Log};
use crate::scan::{trackers, Tracker};
use crate::survey::{Aside, Survey, HOLD};
use crate::{Project, State};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::ops::Range;
use std::path::Path;
use std::sync::OnceLock;

#[path = "edit_words.rs"]
mod words;
pub use words::{goal, section, Part, Section, Words, MAX_SECTION, MAX_WORDS};

/// The largest file, in bytes: what a scan reads.
pub const MAX_FILE: u64 = 600_000;
/// Items added at once, and characters in one of them or in an answer.
pub const MAX_ITEMS: usize = 50;
pub const MAX_TEXT: usize = 300;
/// Places for new items in one file.
const MAX_PLACES: usize = 30;

const STALE: &str =
    "This row is not where it was: the file changed since it was read. Refresh and look again";

#[derive(Deserialize, Clone, Debug)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Edit {
    /// `hash` is that of the item as the owner sees it.
    State {
        file: String,
        line: u32,
        hash: String,
        to: State,
    },
    /// `P0` to `P3`, or none.
    Priority {
        file: String,
        line: u32,
        hash: String,
        to: Option<String>,
    },
    /// `text` is the question as the owner sees it.
    Answer {
        file: String,
        line: u32,
        text: String,
        answer: String,
    },
    /// New checkboxes after this line, one of [`places`].
    Add {
        file: String,
        after: u32,
        /// The heading the owner saw there, so that a line that moved is not taken for another place.
        section: Option<String>,
        items: Vec<String>,
    },
    /// The text or the acceptance check of an item. In this one and the next two, `was` are the words as [`row`], [`goal`] or [`section`]
    /// gave them.
    Words {
        file: String,
        line: u32,
        hash: String,
        part: Part,
        was: String,
        to: String,
    },
    /// The outcome or the success check of a goal.
    Goal {
        file: String,
        line: u32,
        id: String,
        part: Part,
        was: String,
        to: String,
    },
    /// The section that says what the product will not do.
    NotFor {
        file: String,
        was: String,
        to: String,
    },
}

impl Edit {
    pub fn file(&self) -> &str {
        match self {
            Edit::State { file, .. }
            | Edit::Priority { file, .. }
            | Edit::Answer { file, .. }
            | Edit::Add { file, .. }
            | Edit::Words { file, .. }
            | Edit::Goal { file, .. }
            | Edit::NotFor { file, .. } => file,
        }
    }
    pub fn adds(&self) -> bool {
        matches!(self, Edit::Add { .. })
    }
}

/// What would change, as shown before it is saved.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub file: String,
    /// The first line that is taken out or added, from 1.
    pub line: u32,
    /// Up to two lines on either side, as they stay.
    pub above: Vec<String>,
    pub removed: Vec<String>,
    pub added: Vec<String>,
    pub below: Vec<String>,
    /// Of the file as it is and as it would be. Saving needs the same one.
    pub digest: String,
    /// The whole file as it would be.
    #[serde(skip)]
    pub new: Vec<u8>,
    #[serde(skip)]
    noted: Noted,
}

/// What the app can do with one row.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub state: State,
    /// The other states it can be given.
    pub states: Vec<State>,
    pub priority: Option<String>,
    /// The other priorities it can be given; `None` takes it away.
    pub priorities: Vec<Option<String>>,
    #[serde(flatten)]
    pub words: Words,
}

/// Where new items can go.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Place {
    pub file: String,
    pub after: u32,
    /// The heading, or `None` for the end of the file.
    pub section: Option<String>,
    /// Unfinished items that are there now.
    pub open: u32,
}

/// Whether new items may be added.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Gate {
    /// The required needs that are not met, in words.
    pub left: Vec<String>,
    /// Set when the owner said that new items need not wait for them.
    pub aside: Option<Aside>,
    /// It has work items already, so the owner can set the hold aside.
    pub under_way: bool,
}

impl Gate {
    pub fn of(needs: &[Need], survey: Option<&Survey>, under_way: bool) -> Gate {
        Gate {
            left: holding(needs),
            aside: survey.and_then(|s| s.aside.get(HOLD)).cloned(),
            under_way,
        }
    }

    pub fn check(&self) -> Result<(), String> {
        if self.left.is_empty() || (self.under_way && self.aside.is_some()) {
            return Ok(());
        }
        Err(format!(
            "New items wait until the project has everything it requires. What is left: {}",
            self.left.join(" ")
        ))
    }
}

fn re(cell: &'static OnceLock<Regex>, pat: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pat).unwrap())
}

/// `line` with the text in `at` replaced.
fn put(line: &str, at: Range<usize>, new: &str) -> String {
    format!("{}{new}{}", &line[..at.start], &line[at.end..])
}

/// The cells of a table row as [`split_row`] takes them, by their place in the line. With `escapes`, `\|` is a pipe in the text.
fn cells(line: &str, escapes: bool) -> Vec<Range<usize>> {
    let bytes = line.as_bytes();
    let ends = |i: usize| bytes[i] == b'|' && !(escapes && i > 0 && bytes[i - 1] == b'\\');
    let mut from = line.len() - line.trim_start().len();
    let mut to = line.trim_end().len();
    if from < to && ends(from) {
        from += 1;
    }
    if from < to && ends(to - 1) {
        to -= 1;
    }
    let mut out = vec![];
    let mut start = from;
    for i in from..to {
        if ends(i) {
            out.push(start..i);
            start = i + 1;
        }
    }
    out.push(start..to);
    out
}

/// `line` with another text in one cell. The spaces around it stay.
fn put_cell(line: &str, cell: Range<usize>, new: &str) -> String {
    let old = &line[cell.clone()];
    if old.trim().is_empty() {
        return put(line, cell, &format!(" {new} "));
    }
    let start = cell.start + (old.len() - old.trim_start().len());
    put(line, start..start + old.trim().len(), new)
}

struct File<'a> {
    name: &'a str,
    text: &'a str,
    /// Without their line ends.
    lines: Vec<&'a str>,
}

impl<'a> File<'a> {
    fn of(name: &'a str, bytes: &'a [u8]) -> Result<File<'a>, String> {
        if bytes.len() as u64 > MAX_FILE {
            return Err(format!("{name} is larger than the app reads"));
        }
        let text = std::str::from_utf8(bytes)
            .map_err(|_| format!("{name} is not UTF-8 text, so it is left as it is"))?;
        Ok(File {
            name,
            text,
            lines: text.lines().collect(),
        })
    }

    /// Where a line starts, in bytes.
    fn start(&self, ix: usize) -> usize {
        self.text.split_inclusive('\n').take(ix).map(str::len).sum()
    }

    fn with_line(&self, ix: usize, new: &str) -> String {
        let at = self.start(ix);
        put(self.text, at..at + self.lines[ix].len(), new)
    }

    /// The header row of the table that a line is in, and the rows of that table.
    fn table(&self, ix: usize) -> Option<(Vec<String>, Range<usize>)> {
        let row = |i: usize| self.lines[i].trim_start().starts_with('|');
        // as the parser reads it: over the cut line, unless a table is written anew below it
        let is = |i: usize| {
            row(i) || parse::is_cut_line(self.lines[i]) && !parse::starts_table(&self.lines, i + 1)
        };
        if !row(ix) {
            return None;
        }
        let first = (0..=ix).rev().take_while(|i| is(*i));
        let first = first.filter(|i| row(*i) && !parse::is_cut_line(self.lines[*i]));
        let first = first.last()?;
        let end = (ix..self.lines.len()).find(|i| !is(*i));
        Some((
            split_row(self.lines[first]),
            first + 1..end.unwrap_or(self.lines.len()),
        ))
    }

    /// Whether the text of a list row goes on in the next line.
    fn goes_on(&self, ix: usize) -> bool {
        self.lines
            .get(ix + 1)
            .is_some_and(|l| crate::parse::is_more_text(l) && !parse::is_cut_line(l))
    }

    /// The line after everything that belongs to a list row: its other lines and what is nested in it.
    fn after(&self, ix: usize) -> usize {
        let mut at = ix;
        loop {
            // an indented line belongs to the row above, also after empty lines and a cut line
            let is = |i: &usize| {
                !self.lines[*i].trim().is_empty() && !parse::is_cut_line(self.lines[*i])
            };
            let next = (at + 1..self.lines.len()).find(is);
            match next.filter(|i| self.lines[*i].starts_with([' ', '\t'])) {
                Some(i) => at = i,
                None if self.goes_on(at) => at += 1,
                None => return at + 1,
            }
        }
    }

    /// For each line, and for the end, whether a comment or a code block that began above is still open there.
    fn inside(&self) -> Vec<bool> {
        static CODE: OnceLock<Regex> = OnceLock::new();
        let code = re(&CODE, r"`[^`]*`");
        let (mut fence, mut comment) = (None, false);
        let mut out = vec![];
        for l in &self.lines {
            out.push(fence.is_some() || comment);
            let t = l.trim_start();
            // how often the line starts with the mark of a code block
            let sign = t.chars().next().filter(|c| matches!(c, '`' | '~'));
            let long = sign.map_or(0, |c| t.chars().take_while(|x| *x == c).count());
            if let Some((c, n)) = fence {
                // it ends with at least as many of the same, and nothing after them
                if sign == Some(c) && long >= n && t[long..].trim().is_empty() {
                    fence = None;
                }
            } else if !comment && long >= 3 {
                fence = sign.map(|c| (c, long));
            } else {
                let l = code.replace_all(l, "");
                match (l.rfind("<!--"), l.rfind("-->")) {
                    (Some(a), b) if b.is_none_or(|b| b < a) => comment = true,
                    (_, Some(_)) => comment = false,
                    _ => {}
                }
            }
        }
        out.push(fence.is_some() || comment);
        out
    }

    /// The Status cell of a table row, where the cells of the row can be told apart. An escaped pipe is a part of its cell.
    fn status(&self, ix: usize, header: &[String]) -> Option<Range<usize>> {
        let col = status_col(header)?;
        let all = cells(self.lines[ix], true);
        // with a stray pipe only the last column can be found, from the end
        let at = match all.len() > header.len() {
            false => col,
            true if col + 1 == header.len() => all.len() - 1,
            true => return None,
        };
        all.get(at).cloned()
    }
}

fn tick() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    re(&R, r"^\s*([-*+])\s+\[([ xX~/\-])\]\s+")
}

/// One row, wherever it moved in the file.
type Said<'a> = (&'a str, &'a str, Option<&'a str>, State, Kind);

fn said(it: &Item) -> Said<'_> {
    let check = it.done_when.as_deref();
    (&it.text, it.title(), check, it.state, it.kind)
}

/// The items as they would be read, once every row but the one at `line` is seen to be as it was.
fn others_stay(before: &[Item], after: &[Item], line: u32) -> Result<Item, String> {
    let other = || {
        "The app cannot change this row on its own: another row would change with it. Change it in the file".to_string()
    };
    if before.len() != after.len() {
        return Err(other());
    }
    let mut mine = None;
    for (b, a) in before.iter().zip(after) {
        if b.line != a.line || (b.line != line && said(b) != said(a)) {
            return Err(other());
        }
        if a.line == line {
            mine = Some(a.clone());
        }
    }
    mine.ok_or_else(other)
}

/// Which rows each row waits for, by their place among all of them.
fn waits(items: &[Item]) -> Vec<Vec<String>> {
    let mut own = items.to_vec();
    for (n, it) in own.iter_mut().enumerate() {
        it.id = format!("i{n}");
    }
    let named = Named::new(&own);
    let ids = |it| named.waits_for(it).iter().map(|o| o.id.clone()).collect();
    own.iter().map(ids).collect()
}

fn find<'a>(items: &'a [Item], line: u32, hash: &str) -> Result<&'a Item, String> {
    items
        .iter()
        .find(|i| i.line == line && i.hash == hash)
        .ok_or_else(|| STALE.to_string())
}

const ELSEWHERE: &str =
    "The app cannot change this row: it is neither a checkbox nor a row of a table with a Status column";

const CELLS: &str =
    "The app cannot tell the cells of this row apart: it has more or fewer than its table. Change it in the file";

fn word(s: State) -> &'static str {
    match s {
        State::Done => "done",
        State::Partial => "in progress",
        State::Todo => "not started",
        State::Blocked => "blocked",
    }
}

fn with_state(f: &File, ix: usize, to: State) -> Result<String, String> {
    let line = f.lines[ix];
    if let Some(c) = tick().captures(line) {
        let mark = match to {
            State::Done => "x",
            State::Partial => "~",
            State::Todo => " ",
            State::Blocked => return Err("An item is blocked by what its text says".into()),
        };
        return Ok(put(line, c.get(2).unwrap().range(), mark));
    }
    let (header, rows) = f.table(ix).ok_or(ELSEWHERE)?;
    let col = status_col(&header).ok_or(ELSEWHERE)?;
    let at = |i: usize| {
        let row = split_row(f.lines[i]);
        row.get(status_cell(&row, col, header.len())).cloned()
    };
    // the word this table uses, where it is only a word
    let rows = rows.filter(|i| !parse::is_cut_line(f.lines[*i]));
    let used = rows.filter_map(at).find(|c| {
        status_state(c) == Some(to)
            && c.chars().count() <= 20
            && !c.contains(['[', '(', '#'])
            && !c.chars().any(|x| x.is_ascii_digit())
    });
    let new = used.unwrap_or_else(|| {
        match to {
            State::Done => "Done",
            State::Partial => "In progress",
            State::Todo => "Not started",
            State::Blocked => "Blocked",
        }
        .into()
    });
    let cell = f.status(ix, &header).ok_or(CELLS)?;
    Ok(put_cell(line, cell, &new))
}

fn plan_state(
    f: &File,
    role: &FileRole,
    line: u32,
    hash: &str,
    to: State,
) -> Result<(String, Noted), String> {
    let before = parse::parse_markdown(f.name, f.text, role);
    let it = find(&before, line, hash)?;
    if !matches!(it.kind, Kind::Checkbox | Kind::Table) {
        return Err(ELSEWHERE.into());
    }
    if it.state == to {
        return Err(format!("It is already {}", word(to)));
    }
    let ix = line as usize - 1;
    let text = f.with_line(ix, &with_state(f, ix, to)?);
    let after = parse::parse_markdown(f.name, &text, role);
    let now = others_stay(&before, &after, line)?;
    if now.text != it.text {
        return Err(
            "The app cannot change only the state of this row. Change it in the file".into(),
        );
    }
    if now.state != to {
        return Err(format!(
            "The row would still be read as {}, because of its words or its heading. Change it in the file",
            word(now.state)
        ));
    }
    let noted = Noted {
        from: Some(word(it.state).into()),
        to: Some(word(to).into()),
        ..Noted::row("state", it.row_id.clone(), vec![it.hash.clone(), now.hash])
    };
    Ok((text, noted))
}

fn priority_col(header: &[String]) -> Option<usize> {
    header
        .iter()
        .position(|c| matches!(norm(c).as_str(), " priority " | " prio "))
}

/// The priority in the column a table has for it. `None` when there is no such column.
fn priority_cell(f: &File, ix: usize) -> Option<(Range<usize>, Option<String>)> {
    let (header, _) = f.table(ix)?;
    let col = priority_col(&header)?;
    let all = cells(f.lines[ix], true);
    // a stray pipe shifts the cells
    let cell = all.get(col).filter(|_| all.len() == header.len())?.clone();
    let said = priority_of(&f.lines[ix][cell.clone()]);
    Some((cell, said))
}

fn priority_now(f: &File, it: &Item) -> Option<String> {
    match priority_cell(f, it.line as usize - 1) {
        Some((_, said)) => said,
        None => priority_of(it.title()),
    }
}

const MARK: &str = r"\bP[0-3]\b";
const IN_CELL: &str =
    "Something else is written in the priority's column too. Change it in the file";
const IN_TEXT: &str = "The priority is part of the text here. Change it in the file";

/// Where the id a text starts with ends, with the marks around it. 0 without an id.
fn after_id(text: &str) -> usize {
    let marks = |c: char| matches!(c, '*' | '_' | '`' | '[');
    let from = text.len() - text.trim_start_matches(marks).len();
    let Some(id) = parse::row_id(&text[from..]).filter(|id| text[from..].starts_with(id.as_str()))
    else {
        return 0;
    };
    let rest = &text[from + id.len()..];
    // only marks that were opened before it
    let close = match from {
        0 => 0,
        _ => rest.len() - rest.trim_start_matches(['*', '_', '`', ']']).len(),
    };
    from + id.len() + close
}

/// Whether a priority with this text around it is a mark of its own, and not a word of the sentence: at the start, after the id, at the
/// end, or in brackets, bold or code.
fn stands_apart(before: &str, after: &str) -> bool {
    let plain = |c: char| !c.is_alphanumeric();
    let (b, a) = (before.trim_end(), after.trim_start());
    before[after_id(before)..].chars().all(plain)
        || after.chars().all(plain)
        || (b.len() == before.len() && a.len() == after.len())
            && [
                ("(", ")"),
                ("[", "]"),
                ("**", "**"),
                ("**", ":**"),
                ("`", "`"),
            ]
            .iter()
            .any(|(x, y)| b.ends_with(x) && a.starts_with(y))
}

/// The cells that make up the title of a table row, each with its column, and the header of the table.
#[allow(clippy::type_complexity)]
fn title_cells(f: &File, ix: usize) -> Result<(Vec<String>, Vec<(usize, Range<usize>)>), String> {
    let line = f.lines[ix];
    let (header, _) = f.table(ix).ok_or(ELSEWHERE)?;
    let all = cells(line, true);
    if all.len() > header.len() {
        return Err(CELLS.into());
    }
    let status = f.status(ix, &header);
    // the two cells that make up the text of the item, as in `parse_markdown`
    // but not the one of its acceptance check, for which the one that names the task stands in
    let is_check = |n: &usize| {
        header
            .get(*n)
            .is_some_and(|h| crate::done_when::is_header(h))
    };
    let filled: Vec<_> = all
        .iter()
        .cloned()
        .enumerate()
        .filter(|(_, c)| Some(c) != status.as_ref() && !parse::is_blank(&line[c.clone()]))
        .collect();
    // nor a goal, a value or an effort: the first two beside those
    let said: Vec<_> = filled.iter().map(|(n, c)| (*n, &line[c.clone()])).collect();
    let columns = planning::mark_columns(&header);
    let marks = planning::marks(&columns, &said);
    let filled: Vec<_> = filled
        .into_iter()
        .filter(|(n, _)| !marks.contains(n))
        .collect();
    let said: Vec<_> = filled.iter().map(|(n, c)| (*n, &line[c.clone()])).collect();
    let (two, others) = filled.split_at(planning::title_len(&columns, &said));
    let texts: Vec<_> = all.iter().map(|c| line[c.clone()].trim()).collect();
    // as `Body::of_cells` judges them: a check in a cell says nothing of the row
    let own: Vec<_> = texts.iter().map(|c| crate::done_when::split(c).0).collect();
    let said = |cells: &[(usize, Range<usize>)]| -> Vec<(usize, &str)> {
        let cells = cells.iter().filter(|(n, _)| !is_check(n));
        cells.map(|(n, _)| (*n, own[*n].trim())).collect()
    };
    // what stands after a check that was cut is not in the column it seems to be in
    let before = |n: &usize| two.last().is_some_and(|(last, _)| n <= last);
    let mut checks = (0..texts.len()).filter(is_check).filter(before);
    if checks.any(|n| crate::done_when::cut_into(&texts, n) > 0) {
        return Err(CELLS.into());
    }
    let task = two
        .iter()
        .any(|(n, _)| is_check(n))
        .then(|| parse::stand_in(&header, &said(two), &said(others)))
        .flatten();
    let standing_in = others.iter().filter(|(n, _)| Some(*n) == task);
    let of_text = two
        .iter()
        .chain(standing_in)
        .filter(|(n, _)| !is_check(n))
        .cloned();
    let of_text = of_text.collect();
    Ok((header, of_text))
}

fn with_priority(f: &File, ix: usize, it: &Item, to: Option<&str>) -> Result<String, String> {
    static OLD: OnceLock<Regex> = OnceLock::new();
    let line = f.lines[ix];
    if let Some((cell, _)) = priority_cell(f, ix) {
        let old = line[cell.clone()].trim();
        if decisions::said(old).is_none() {
            return Ok(put_cell(line, cell, to.unwrap_or("—")));
        }
        // what else is written there stays
        let mut all = re(&OLD, MARK).find_iter(&line[cell.clone()]);
        let (Some(m), None) = (all.next(), all.next()) else {
            return Err(IN_CELL.into());
        };
        let bare = old.trim_matches(|c: char| !c.is_alphanumeric()).len() == 2;
        return match to {
            Some(to) => Ok(put(line, cell.start + m.start()..cell.start + m.end(), to)),
            None if bare => Ok(put_cell(line, cell, "—")),
            None => Err(IN_CELL.into()),
        };
    }
    // where the text of the item is
    let body = match (tick().find(line), it.kind) {
        (Some(m), Kind::Checkbox) => m.end()..line.trim_end().len(),
        (_, Kind::Table) => {
            let (header, of_text) = title_cells(f, ix)?;
            let holds = |c: &Range<usize>| {
                priority_of(&crate::done_when::blank(&line[c.clone()])).is_some()
            };
            // a new one does not go to a goal, a value or an effort
            let columns = planning::mark_columns(&header);
            let mut own = of_text
                .iter()
                .filter(|(n, _)| !planning::is_aside(&columns, *n));
            let (_, first) = own.next().or(of_text.first()).ok_or(ELSEWHERE)?;
            let named = &line[first.clone()];
            let id = parse::row_id(&clean(named)).is_some() || parse::is_only_an_id(named);
            // only where that column names the task: the mark says nothing about an owner or a milestone
            let task = own
                .next()
                .filter(|(n, _)| id && parse::is_task(&header[*n]));
            let held = of_text.iter().find(|(_, c)| holds(c));
            let cell = held.or(task).map_or(first, |(_, c)| c).clone();
            let old = &line[cell.clone()];
            let start = cell.start + (old.len() - old.trim_start().len());
            start..start + old.trim().len()
        }
        _ => return Err(ELSEWHERE.into()),
    };
    let text = &line[body.clone()];
    // a priority that an acceptance check mentions is not the item's
    let masked = crate::done_when::blank(text);
    if priority_of(&masked).is_some() {
        let old = re(&OLD, MARK);
        let m = old.find(&masked).unwrap();
        static MANY: OnceLock<Regex> = OnceLock::new();
        let many = re(
            &MANY,
            r"\bP[0-3]\s*(?:[/,&+–—-]|\b(?:or|and|to)\b)\s*P[0-3]\b",
        );
        // a goal, a value or an effort after it is no word of the sentence
        let after = planning::without_marks(&masked[m.end()..]);
        if many.is_match(&masked) || !stands_apart(&masked[..m.start()], &after) {
            return Err(IN_TEXT.into());
        }
        let at = body.start + m.start()..body.start + m.end();
        let Some(to) = to else {
            static GONE: OnceLock<Regex> = OnceLock::new();
            // with what stands around it, so that nothing empty is left
            let gone = re(
                &GONE,
                r"^(?:\*\*P[0-3]:?\*\*:?|`P[0-3]`:?|\(P[0-3]\)|P[0-3][:,]?)(?:\s+|$)|\s+(?:\*\*P[0-3]\*\*|`P[0-3]`|\(P[0-3]\)|P[0-3])(?:$|(\s|[.,;:]))",
            );
            let c = gone
                .captures_iter(text)
                .find(|c| c.get(0).unwrap().range().contains(&m.start()))
                .ok_or(IN_TEXT)?;
            let all = c.get(0).unwrap();
            let stay = c.get(1).map_or("", |s| s.as_str());
            return Ok(put(
                line,
                body.start + all.start()..body.start + all.end(),
                stay,
            ));
        };
        return Ok(put(line, at, to));
    }
    let Some(to) = to else {
        return Err("It has no priority".into());
    };
    // at the end, so that a row which names this one still finds it; not where the end is cut off or in the middle of a sentence
    let beside_id = it.kind == Kind::Table && parse::is_only_an_id(text);
    let short = it.full_text.is_none() && it.text.chars().count() < 230 && !f.goes_on(ix);
    if short || beside_id {
        return Ok(put(line, body.end..body.end, &format!(" ({to})")));
    }
    let id = after_id(text);
    let at = body.start + id;
    let new = if id > 0 {
        format!(" ({to})")
    } else {
        format!("{to} ")
    };
    Ok(put(line, at..at, &new))
}

fn plan_priority(
    f: &File,
    role: &FileRole,
    line: u32,
    hash: &str,
    to: Option<&str>,
) -> Result<(String, Noted), String> {
    if to.is_some_and(|p| !matches!(p, "P0" | "P1" | "P2" | "P3")) {
        return Err("A priority is P0, P1, P2 or P3".into());
    }
    let before = parse::parse_markdown(f.name, f.text, role);
    let it = find(&before, line, hash)?;
    let from = priority_now(f, it);
    if from.as_deref() == to {
        return Err("It has that priority already".into());
    }
    let ix = line as usize - 1;
    let text = f.with_line(ix, &with_priority(f, ix, it, to)?);
    let after = parse::parse_markdown(f.name, &text, role);
    let now = others_stay(&before, &after, line)?;
    let new = File::of(f.name, text.as_bytes())?;
    if now.state != it.state || now.row_id != it.row_id || priority_now(&new, &now).as_deref() != to
    {
        return Err("The app cannot set the priority of this row. Change it in the file".into());
    }
    if waits(&before) != waits(&after) {
        return Err("Another item names this one by its text and would no longer find it. Change both in the file".into());
    }
    let noted = Noted {
        from: Some(from.unwrap_or_else(|| "none".into())),
        to: Some(to.unwrap_or("none").into()),
        ..Noted::row(
            "priority",
            it.row_id.clone(),
            vec![it.hash.clone(), now.hash],
        )
    };
    Ok((text, noted))
}

/// One line of the owner's or of an AI: nothing unseen, no control characters, and no start of a comment, which would hide what follows.
fn one_line(s: &str, what: &str, most: usize) -> Result<String, String> {
    let seen: String = s.chars().filter(|c| !unseen(*c)).collect();
    as_one_line(&seen, what, most)
}

/// The same for a text from which what is unseen was taken already.
fn as_one_line(seen: &str, what: &str, most: usize) -> Result<String, String> {
    let one =
        plain_text(&seen.split_whitespace().collect::<Vec<_>>().join(" ")).replace("<!--", "< !--");
    let one = one.trim().to_string();
    if one.is_empty() {
        return Err(format!("{what} is empty"));
    }
    if one.chars().count() > most {
        return Err(format!("{what} is longer than {most} characters"));
    }
    Ok(one)
}

fn plan_answer(
    f: &File,
    line: u32,
    text: &str,
    answer: &str,
    today: &str,
) -> Result<(String, Noted), String> {
    let answer = one_line(answer, "The answer", MAX_TEXT)?;
    if decisions::said(&answer).is_none() {
        return Err("Write what was decided".into());
    }
    let read = |t: &str| decisions::parse(f.name, t, LogKind::Decision);
    let before = read(f.text);
    let e = before
        .iter()
        .find(|e| e.line == line && e.text == text)
        .ok_or(STALE)?;
    if e.state != LogState::Open {
        return Err("This decision is not open".into());
    }
    let ix = line as usize - 1;
    let row = f.lines[ix];
    let new = if row.trim_start().starts_with('|') {
        answered_cells(f, ix, &answer, today)?
    } else {
        if f.goes_on(ix) {
            return Err(
                "This question goes on over more than one line. Answer it in the file".into(),
            );
        }
        static BOX: OnceLock<Regex> = OnceLock::new();
        // a decision can also be a numbered row
        let mark = re(&BOX, r"^\s*(?:[-*+]|\d+[.)])\s+\[([ xX~/\-])\]\s+");
        let ticked = mark.captures(row).map_or(row.to_string(), |c| {
            put(row, c.get(1).unwrap().range(), "x")
        });
        let end = ticked.trim_end().len();
        let (join, by) = if ticked[..end].ends_with(['?', '.', '!']) {
            ("", "Decided")
        } else {
            (",", "decided")
        };
        put(
            &ticked,
            end..end,
            &format!("{join} {by} by the owner on {today}: {answer}"),
        )
    };
    let all = f.with_line(ix, &new);
    let after = read(&all);
    let same = |(b, a): (&LogEntry, &LogEntry)| {
        if b.line != line {
            return a == b;
        }
        a.line == line
            && a.text == b.text
            && a.state == LogState::Closed
            && a.answer == decisions::said(&answer)
    };
    if before.len() != after.len() || !before.iter().zip(&after).all(same) {
        return Err("The app cannot write this answer so that it is read back as you gave it. Write it in the file".into());
    }
    let hash = crate::queue::item_hash(&e.text);
    Ok((all, Noted::row("answer", e.row_id.clone(), vec![hash])))
}

fn answered_cells(f: &File, ix: usize, answer: &str, today: &str) -> Result<String, String> {
    let line = f.lines[ix];
    let (header, _) = f.table(ix).ok_or(STALE)?;
    let cols = Columns::of(&header, LogKind::Decision).ok_or(STALE)?;
    let col = cols.answer.ok_or(
        "This table has no column for the answer, such as Decision or Answer. Write it in the file",
    )?;
    let all = cells(line, true);
    let empty = |c: usize| {
        all.get(c)
            .is_some_and(|r| decisions::said(&line[r.clone()]).is_none())
    };
    if !empty(col) {
        return Err(
            "Something is written in the answer's column already. Change it in the file".into(),
        );
    }
    let mut set = vec![(col, answer.replace('|', "\\|"))];
    // what is filled in already stays
    for (c, text) in [(cols.date, today), (cols.by, "owner")] {
        set.extend(
            c.filter(|c| *c != col && empty(*c))
                .map(|c| (c, text.to_string())),
        );
    }
    if let Some(c) = cols.status {
        if c >= all.len() {
            return Err("This row has fewer cells than its table. Answer it in the file".into());
        }
        set.push((c, "Decided".into()));
    }
    // from the right, so that the places further left stay true
    set.sort_by_key(|(c, _)| std::cmp::Reverse(*c));
    Ok(set.iter().fold(line.to_string(), |l, (c, text)| {
        put_cell(&l, all[*c].clone(), text)
    }))
}

/// The file with `rows` after its first `after` lines.
fn inserted(f: &File, after: usize, rows: &[String]) -> String {
    let at = f.start(after);
    let end = if f.text.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let list = |l: &str| tick().is_match(l) || l.starts_with([' ', '\t']);
    let mut new = String::new();
    let last = f.lines[..after.min(f.lines.len())].last();
    if at == f.text.len() && !f.text.is_empty() && !f.text.ends_with('\n') {
        new.push_str(end);
    }
    if at == f.text.len() && last.is_some_and(|l| !l.trim().is_empty() && !list(l)) {
        new.push_str(end);
    }
    for r in rows {
        new.push_str(r);
        new.push_str(end);
    }
    put(f.text, at..at, &new)
}

/// The new items as they would be read. Every other row has to stay as it was.
fn added(
    f: &File,
    role: &FileRole,
    before: &[Item],
    text: &str,
    items: &[String],
) -> Result<Vec<Item>, String> {
    let mut after = parse::parse_markdown(f.name, text, role);
    let first = f
        .lines
        .iter()
        .zip(text.lines())
        .take_while(|(a, b)| **a == *b)
        .count() as u32;
    let start = after
        .iter()
        .position(|i| i.line > first && items.first().is_some_and(|t| clean(t) == i.text));
    let bad = "These cannot be added here so that the app reads them back as they are. Shorten or reword them, or add them in the file";
    let start = start
        .filter(|s| s + items.len() <= after.len())
        .ok_or(bad)?;
    let new: Vec<Item> = after.drain(start..start + items.len()).collect();
    let as_given = new
        .iter()
        .zip(items)
        .all(|(i, t)| i.text == clean(t) && i.kind == Kind::Checkbox);
    let stay = before.len() == after.len()
        && before
            .iter()
            .zip(&after)
            .all(|(b, a)| said(b) == said(a) && b.section == a.section);
    if !as_given || !stay {
        return Err(bad.into());
    }
    Ok(new)
}

fn places_in(f: &File, role: &FileRole) -> Vec<Place> {
    static HEAD: OnceLock<Regex> = OnceLock::new();
    let head = re(&HEAD, r"^#{1,6}\s+(.*?)\s*#*\s*$");
    let before = parse::parse_markdown(f.name, f.text, role);
    let mut out: Vec<Place> = vec![];
    let mut under = None;
    let inside = f.inside();
    for it in before.iter().filter(|i| i.kind == Kind::Checkbox) {
        let ix = it.line as usize - 1;
        if inside[ix] {
            continue;
        }
        let heading = (0..ix)
            .rev()
            .find(|i| !inside[*i] && head.is_match(f.lines[*i]));
        if out.is_empty() || heading != under {
            under = heading;
            out.push(Place {
                file: f.name.into(),
                after: 0,
                section: heading.map(|h| clean(&head.captures(f.lines[h]).unwrap()[1])),
                open: 0,
            });
        }
        let p = out.last_mut().unwrap();
        p.after = f.after(ix) as u32;
        p.open += u32::from(it.state != State::Done);
    }
    // those with work left first, where there are too many
    if out.len() > MAX_PLACES - 1 {
        let mut open = 0;
        let left = out.iter().filter(|p| p.open > 0).count();
        out.retain(|p| {
            open += usize::from(p.open > 0);
            p.open > 0 && left - open < MAX_PLACES - 1
        });
    }
    let end = f.lines.len() as u32;
    if out.iter().all(|p| p.after != end || p.section.is_none()) {
        out.retain(|p| p.after != end);
        out.push(Place {
            file: f.name.into(),
            after: end,
            section: None,
            open: 0,
        });
    }
    // only where a new item would be read as one that can be started
    let probe = ["Something that no row says yet".to_string()];
    out.retain(|p| {
        if inside[p.after as usize] {
            return false;
        }
        let text = inserted(f, p.after as usize, &rows_at(f, p.after as usize, &probe));
        added(f, role, &before, &text, &probe).is_ok_and(|n| n[0].state == State::Todo)
    });
    out
}

/// As checkboxes, with the bullet of the row above.
fn rows_at(f: &File, after: usize, items: &[String]) -> Vec<String> {
    let above = f.lines[..after.min(f.lines.len())].iter().rev();
    let bullet = above
        .filter(|l| !l.starts_with([' ', '\t']))
        .find_map(|l| tick().captures(l))
        .map_or("-".into(), |c| c[1].to_string());
    items.iter().map(|t| format!("{bullet} [ ] {t}")).collect()
}

fn plan_add(
    f: &File,
    role: &FileRole,
    after: u32,
    section: Option<&str>,
    items: &[String],
) -> Result<(String, Noted), String> {
    if items.is_empty() {
        return Err("Write at least one item".into());
    }
    if items.len() > MAX_ITEMS {
        return Err(format!("At most {MAX_ITEMS} items can be added at once"));
    }
    let here = |p: &Place| p.after == after && p.section.as_deref() == section;
    if !places_in(f, role).iter().any(here) {
        return Err(
            "The place for the new items is gone: the file changed since it was read. Look again"
                .into(),
        );
    }
    let items = items
        .iter()
        .map(|t| one_line(t, "An item", MAX_TEXT))
        .collect::<Result<Vec<_>, _>>()?;
    let before = parse::parse_markdown(f.name, f.text, role);
    // the same work with another acceptance check is the same item
    // and so it is with another goal, value or effort
    let title = |t: &str| {
        let own = crate::done_when::split(t).0;
        clean(&planning::without_marks_but(&own, &own))
    };
    for (n, t) in items.iter().enumerate() {
        let text = title(t);
        if before.iter().any(|i| i.name() == text) || items[..n].iter().any(|o| title(o) == text) {
            return Err(format!("This item is in the list already: {text}"));
        }
    }
    let text = inserted(f, after as usize, &rows_at(f, after as usize, &items));
    let new = added(f, role, &before, &text, &items)?;
    let hashes = new.into_iter().map(|i| i.hash).collect();
    Ok((text, Noted::row("add", None, hashes)))
}

fn tracker(root: &Path, file: &str) -> Result<Tracker, String> {
    trackers(root)
        .into_iter()
        .find(|t| t.file == file)
        .ok_or_else(|| format!("{file} is not a file this project's items are read from"))
}

const NO_ITEMS: &str = "The app does not change the rows of this file";

/// What `edit` would make of the file, whose bytes the caller read. `now` gives the date of an answer.
pub fn plan(root: &Path, bytes: &[u8], edit: &Edit, now: i64) -> Result<Change, String> {
    let f = File::of(edit.file(), bytes)?;
    let (text, noted) = match edit {
        Edit::Goal {
            line,
            id,
            part,
            was,
            to,
            ..
        } => words::plan_goal(root, &f, (*line, id), *part, was, to)?,
        Edit::NotFor { was, to, .. } => words::plan_not_for(root, &f, was, to)?,
        _ => plan_row(root, &f, edit, now)?,
    };
    if text.len() as u64 > MAX_FILE {
        return Err(format!("{} would be larger than the app reads", f.name));
    }
    Ok(shown(&f, text, noted))
}

/// A change to the rows of a tracker.
fn plan_row(root: &Path, f: &File, edit: &Edit, now: i64) -> Result<(String, Noted), String> {
    let t = tracker(root, f.name)?;
    let role = t.items.as_ref().ok_or(NO_ITEMS);
    match edit {
        Edit::State { line, hash, to, .. } => plan_state(f, role?, *line, hash, *to),
        Edit::Priority { line, hash, to, .. } => {
            plan_priority(f, role?, *line, hash, to.as_deref())
        }
        Edit::Answer {
            line, text, answer, ..
        } => {
            if t.log != Some(LogKind::Decision) {
                return Err(NO_ITEMS.into());
            }
            plan_answer(f, *line, text, answer, &iso_utc(now)[..10])
        }
        Edit::Add {
            after,
            section,
            items,
            ..
        } => plan_add(f, role?, *after, section.as_deref(), items),
        Edit::Words {
            line,
            hash,
            part,
            was,
            to,
            ..
        } => {
            let out = words::plan_item(f, role?, (*line, hash), *part, was, to)?;
            words::named_stay(root, f.name, *line, &out.0)?;
            Ok(out)
        }
        Edit::Goal { .. } | Edit::NotFor { .. } => Err(NO_ITEMS.into()),
    }
}

fn shown(f: &File, text: String, mut noted: Noted) -> Change {
    let new: Vec<&str> = text.lines().collect();
    let same = f.lines.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let most = f.lines.len().min(new.len()) - same;
    let tail = f.lines.iter().rev().zip(new.iter().rev());
    let tail = tail.take(most).take_while(|(a, b)| a == b).count();
    let own = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let mut hash = Sha256::new();
    for part in [f.name.as_bytes(), f.text.as_bytes(), text.as_bytes()] {
        hash.update((part.len() as u64).to_le_bytes());
        hash.update(part);
    }
    let (end_old, end_new) = (f.lines.len() - tail, new.len() - tail);
    noted.file = f.name.into();
    noted.line = same as u32 + 1;
    Change {
        file: f.name.into(),
        line: same as u32 + 1,
        above: own(&new[same.saturating_sub(2)..same]),
        removed: own(&f.lines[same..end_old]),
        added: own(&new[same..end_new]),
        below: own(&new[end_new..new.len().min(end_new + 2)]),
        digest: hash.finalize().iter().map(|b| format!("{b:02x}")).collect(),
        noted,
        new: text.into_bytes(),
    }
}

fn read(root: &Path, file: &str) -> Result<Vec<u8>, String> {
    let full = crate::manifest::resolve_inside(root, file)
        .ok_or_else(|| format!("{file} is not a file of the project"))?;
    let size = std::fs::metadata(&full).map_err(|e| format!("{file}: {e}"))?;
    if size.len() > MAX_FILE {
        return Err(format!("{file} is larger than the app reads"));
    }
    std::fs::read(&full).map_err(|e| format!("{file}: {e}"))
}

/// [`plan`] of the file as it is now.
pub fn preview(root: &Path, edit: &Edit, now: i64) -> Result<Change, String> {
    if !matches!(edit, Edit::Goal { .. } | Edit::NotFor { .. }) {
        tracker(root, edit.file())?;
    }
    plan(root, &read(root, edit.file())?, edit, now)
}

/// What can be done with one item. Each choice was tried, so that none is offered which would be refused.
pub fn row(root: &Path, file: &str, line: u32, hash: &str) -> Result<Row, String> {
    let t = tracker(root, file)?;
    let role = t.items.as_ref().ok_or(NO_ITEMS)?;
    let bytes = read(root, file)?;
    let f = File::of(file, &bytes)?;
    let items = parse::parse_markdown(file, f.text, role);
    let it = find(&items, line, hash)?;
    let states = [State::Todo, State::Partial, State::Done];
    let priorities = [None, Some("P0"), Some("P1"), Some("P2"), Some("P3")];
    Ok(Row {
        state: it.state,
        states: states
            .into_iter()
            .filter(|s| plan_state(&f, role, line, hash, *s).is_ok())
            .collect(),
        priority: priority_now(&f, it),
        priorities: priorities
            .into_iter()
            .filter(|p| plan_priority(&f, role, line, hash, *p).is_ok())
            .map(|p| p.map(String::from))
            .collect(),
        words: words::of_item(&f, it),
    })
}

/// Every place where new items can go, in the order of the files.
pub fn places(root: &Path) -> Vec<Place> {
    let mut out = vec![];
    for t in trackers(root) {
        // the open questions of a spec are not a list of work
        let Some(role) = t.items.as_ref().filter(|r| !r.spec) else {
            continue;
        };
        let Ok(bytes) = read(root, &t.file) else {
            continue;
        };
        if let Ok(f) = File::of(&t.file, &bytes) {
            out.extend(places_in(&f, role));
        }
    }
    out
}

/// An unfinished item that a new one can wait for.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Before {
    pub text: String,
    /// What the new row says after "depends on" to mean this item.
    pub name: String,
}

/// The items of all files, each with its place among them as id, and whether it is in a spec. `instead`: a file and the text to read for it.
fn all_items(root: &Path, instead: Option<(&str, &str)>) -> (Vec<Item>, Vec<bool>) {
    let mut items = vec![];
    for t in trackers(root) {
        let other = instead.filter(|(file, _)| *file == t.file);
        let bytes = match other {
            Some((_, text)) => Ok(text.as_bytes().to_vec()),
            None => read(root, &t.file),
        };
        let (Some(role), Ok(bytes)) = (t.items.as_ref(), bytes) else {
            continue;
        };
        if let Ok(f) = File::of(&t.file, &bytes) {
            for it in parse::parse_markdown(&t.file, f.text, role) {
                let id = format!("i{}", items.len());
                items.push((Item { id, ..it }, role.spec));
            }
        }
    }
    items.into_iter().unzip()
}

/// The unfinished items that can be named so that the app finds them again, in the order of the files. Not the open questions
/// of a spec.
pub fn can_wait_for(root: &Path) -> Vec<Before> {
    let (all, spec) = all_items(root, None);
    let named = Named::new(&all);
    let goals = crate::goals::read(root).into_iter().map(|g| g.id).collect();
    let work = all.iter().zip(spec).filter(|(_, spec)| !spec);
    work.filter(|(i, _)| i.state != State::Done)
        .filter_map(|(i, _)| {
            let name = named.name_for(i, &goals)?;
            let text = i.title().to_string();
            Some(Before { text, name })
        })
        .collect()
}

/// The kind of the line in the project's record: one saved change to a file, without its text.
pub(crate) const KIND: &str = "itemEdit";

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
struct Noted {
    by: String,
    /// `state`, `priority`, `answer`, `add`, `text`, `check`, `goal`, `goalCheck` or `notFor`.
    what: String,
    file: String,
    line: u32,
    /// The id of the row or the goal.
    row: Option<String>,
    /// The hashes of the item or the words before and after, of the decision, or of each new item.
    items: Vec<String>,
    from: Option<String>,
    to: Option<String>,
    /// How many required needs were not met when items were added all the same.
    #[serde(default)]
    early: usize,
}

const WORDS: [&str; 9] = [
    "done",
    "in progress",
    "not started",
    "blocked",
    "none",
    "P0",
    "P1",
    "P2",
    "P3",
];

impl Noted {
    fn row(what: &str, row: Option<String>, items: Vec<String>) -> Noted {
        Noted {
            by: "owner".into(),
            what: what.into(),
            row,
            items,
            ..Noted::default()
        }
    }
}

pub(crate) fn valid(data: &Value) -> bool {
    Noted::deserialize(data).is_ok_and(|n| {
        let word = |w: &Option<String>| w.as_deref().is_none_or(|w| WORDS.contains(&w));
        matches!(
            n.what.as_str(),
            "state"
                | "priority"
                | "answer"
                | "add"
                | "text"
                | "check"
                | "goal"
                | "goalCheck"
                | "notFor"
        ) && !n.items.is_empty()
            && word(&n.from)
            && word(&n.to)
    })
}

/// Note a saved change in the project's record. `early`: how many required needs were not met when items were added.
pub fn note(
    data_dir: &Path,
    p: &Project,
    change: &Change,
    early: usize,
    now: i64,
) -> Result<(), String> {
    let mut line = json!(Noted {
        early,
        ..change.noted.clone()
    });
    line["repo"] = json!(slug_of(p));
    record::add_line(&record::record_file(data_dir, p), now, |log| {
        if log.truncated {
            return Err("the saved record is larger than the app reads".into());
        }
        Ok(Some((KIND, line)))
    })?;
    Ok(())
}

/// The saved changes that `takes` puts in the range, for the audit export. With `redact`, files are not named.
pub(crate) fn lines(
    log: &Log,
    takes: &dyn Fn(&str) -> bool,
    redact: bool,
) -> Vec<(String, String)> {
    let words = |e: &Event| {
        let n = Noted::deserialize(&e.data).ok()?;
        let at = if redact {
            String::new()
        } else {
            format!(" in {}, line {}", n.file, n.line)
        };
        let row = n.row.as_deref().unwrap_or("an item");
        let step = |what: &str| {
            let (from, to) = (n.from.as_deref()?, n.to.as_deref()?);
            Some(format!("set {what}{row}{at} from {from} to {to}"))
        };
        let did = match n.what.as_str() {
            "state" => step("")?,
            "priority" => step("the priority of ")?,
            "answer" => format!("answered {}{at}", n.row.as_deref().unwrap_or("a decision")),
            "text" => format!("changed the text of {row}{at}"),
            "check" => format!("changed the acceptance check of {row}{at}"),
            "goal" => format!("changed the goal {row}{at}"),
            "goalCheck" => format!("changed the success check of the goal {row}{at}"),
            "notFor" => format!("changed what the project will not do{at}"),
            _ => {
                let early = match n.early {
                    0 => String::new(),
                    1 => ", while 1 required thing was not met".into(),
                    many => format!(", while {many} required things were not met"),
                };
                let many = if n.items.len() == 1 { "item" } else { "items" };
                format!("added {} {many}{at}{early}", n.items.len())
            }
        };
        Some((e.at.clone(), plain_text(&format!("{} {did}", n.by))))
    };
    let mine = log.events.iter().filter(|e| e.kind == KIND && takes(&e.at));
    mine.filter_map(words).collect()
}

#[cfg(test)]
#[path = "edit_items_tests.rs"]
mod tests;
