//! Plans the changes of words (docs/specs/companion.md, section 9): the text or the acceptance check of one item, the outcome or the
//! success check of one goal, or the section of a design document that says what the product will not do.
//!
//! The owner gets the words as the file has them and sends them back with the new ones, so that a change made in the file meanwhile is
//! seen. Each plan is read back: what was changed has to say what the owner wrote, and everything else what it said before.

use super::*;
use crate::done_when::{self, TOKEN};
use crate::goals::{self, Goal};
use crate::{brief, design_doc, manifest};

/// The longest text of an item, and of either part of a goal, in characters.
pub const MAX_WORDS: usize = 2000;
/// The longest section, in characters.
pub const MAX_SECTION: usize = 4000;

/// Which words of an item or a goal.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Part {
    Text,
    Check,
}

/// The words of an item or a goal as the file has them. `None`: they can only be changed in the file. A check that is not written down is
/// empty.
#[derive(Serialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Words {
    pub text: Option<String>,
    pub check: Option<String>,
}

/// The lines below the heading that says what the product will not do.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Section {
    pub file: String,
    pub text: String,
}

const UNREAD: &str =
    "The app cannot write this so that it is read back as you gave it. Reword it, or change it in the file";
const SAME: &str = "These are the words that are there now";
const MORE_LINES: &str = "This goes on over more than one line. Change it in the file";
const MARKS: &str =
    "A bold mark, a link or a bracket around these words cannot be told from them. Change it in the file";
const HIDDEN: &str =
    "This stands in a comment or a code block, or has a comment in it. Change it in the file";
const NO_TEXT: &str =
    "Nothing says for sure which column of this row is its text. Change it in the file";

/// Refuses a line that a reader does not see, or that holds a comment: its words cannot be shown as they are.
fn own_line(f: &File, ix: usize) -> Result<(), String> {
    let comment = |l: &&str| l.contains("<!--") || l.contains("-->");
    match (f.inside().get(ix), f.lines.get(ix).filter(|l| !comment(l))) {
        (Some(false), Some(_)) => Ok(()),
        _ => Err(HIDDEN.into()),
    }
}

/// New words without what cannot be seen. What joins letters or the parts of an emoji stays where the old words have it too.
fn seen(new: &str, was: &str) -> String {
    let joins = |c: char| matches!(c, '\u{200c}' | '\u{200d}' | '\u{fe0f}');
    let mut before = None;
    let mut out = String::new();
    for c in new.chars() {
        let had = || before.is_some_and(|b: char| was.contains(&format!("{b}{c}")));
        if !unseen(c) || (joins(c) && had()) {
            out.push(c);
        }
        before = Some(c);
    }
    out
}

/// Whether every mark, link and bracket that opens in these words also closes in them, so that others can take their place.
fn is_whole(words: &str) -> bool {
    let even = |mark: &str| words.matches(mark).count().is_multiple_of(2);
    let closed = |open: char, close: char| {
        let depth = words.chars().try_fold(0_usize, |n, c| match c {
            c if c == open => Some(n + 1),
            c if c == close => n.checked_sub(1),
            _ => Some(n),
        });
        depth == Some(0)
    };
    even("**") && even("__") && even("`") && closed('[', ']') && closed('(', ')')
}

/// Whether a table row still has its cells: a `\` at the end of a text would join it with the next one.
fn cells_stay(old: &str, new: &str) -> bool {
    cells(old, true).len() == cells(new, true).len()
}

/// In a table a pipe in a cell is written `\|`.
fn unescaped(cell: &str) -> String {
    cell.trim().replace("\\|", "|")
}

fn trimmed(line: &str, at: Range<usize>) -> Range<usize> {
    let old = &line[at.clone()];
    let start = at.start + (old.len() - old.trim_start().len());
    start..start + old.trim().len()
}

/// Where the text of an item is in its line, with an acceptance check that is written into it.
fn text_span(f: &File, ix: usize, it: &Item) -> Result<Range<usize>, String> {
    let line = f.lines[ix];
    if it.kind == Kind::Checkbox {
        let mark = tick().find(line).ok_or(ELSEWHERE)?;
        if f.goes_on(ix) {
            return Err(MORE_LINES.into());
        }
        return Ok(mark.end()..line.trim_end().len());
    }
    let (header, cells) = title_cells(f, ix)?;
    let words = |c: &Range<usize>| !parse::is_only_an_id(&line[c.clone()]);
    let named = cells
        .iter()
        .find(|(n, c)| parse::is_task(&header[*n]) && words(c));
    let only = cells.first().filter(|(_, c)| cells.len() == 1 && words(c));
    let (_, cell) = named.or(only).ok_or(NO_TEXT)?;
    let cell = trimmed(line, cell.clone());
    // the reader takes such a cell for two
    if line[cell.clone()].contains('|') {
        return Err(NO_TEXT.into());
    }
    Ok(cell)
}

fn text_of(line: &str, span: &Range<usize>) -> String {
    done_when::split(&line[span.clone()]).0.trim().to_string()
}

/// Where the acceptance check of an item is, or can be put.
enum Spot {
    /// A table cell.
    Cell(Range<usize>),
    /// A whole `(done when: …)`, and the text around it.
    Token(Range<usize>, Range<usize>),
    /// What a line below the row says after "Done when:".
    Below(usize, Range<usize>),
    /// There is none: after the text.
    After(usize),
}

fn check_spot(f: &File, ix: usize, it: &Item) -> Result<Spot, String> {
    let line = f.lines[ix];
    let says = |s: &str| done_when::said(s).is_some();
    let (mut columns, mut spans) = (vec![], vec![]);
    if it.kind == Kind::Checkbox {
        spans.push(tick().find(line).ok_or(ELSEWHERE)?.end()..line.trim_end().len());
    } else {
        let (header, _) = f.table(ix).ok_or(ELSEWHERE)?;
        let all = cells(line, true);
        if all.len() != header.len() {
            return Err(CELLS.into());
        }
        for (cell, name) in all.into_iter().zip(&header) {
            match done_when::is_header(name) {
                true => columns.push(cell),
                false => spans.push(cell),
            }
        }
    }
    if let Some(c) = columns.iter().find(|c| says(&line[(*c).clone()])) {
        return Ok(Spot::Cell(c.clone()));
    }
    let mut tokens = vec![];
    for span in spans {
        for (at, closed) in done_when::tokens(&line[span.clone()]) {
            let at = span.start + at.start..span.start + at.end;
            let inside = at.start + TOKEN.len()..at.end - usize::from(closed);
            tokens.push((says(&line[inside]), at, trimmed(line, span.clone())));
        }
    }
    if let Some((_, at, span)) = tokens.iter().find(|(says, ..)| *says) {
        return Ok(Spot::Token(at.clone(), span.clone()));
    }
    if it.kind == Kind::Checkbox && it.done_when.is_some() {
        for below in ix + 1..f.after(ix) {
            let l = f.lines[below];
            let Some(said) = done_when::line_below(l) else {
                continue;
            };
            if done_when::said(said) != it.done_when {
                continue;
            }
            own_line(f, below)?;
            if f.goes_on(below) {
                return Err(MORE_LINES.into());
            }
            // it is the end of its line
            let at = trimmed(l, l.len() - said.len()..l.len());
            return match is_whole(&l[at.clone()]) {
                true => Ok(Spot::Below(below, at)),
                false => Err(MARKS.into()),
            };
        }
        return Err(
            "The app did not find where this check is written. Change it in the file".into(),
        );
    }
    if let Some(c) = columns.first() {
        return Ok(Spot::Cell(c.clone()));
    }
    if let Some((_, at, span)) = tokens.first() {
        return Ok(Spot::Token(at.clone(), span.clone()));
    }
    let at = text_span(f, ix, it)?;
    // its goal, value and effort stay at the end
    Ok(Spot::After(
        at.start + marks::split_end(&line[at.clone()]).0.len(),
    ))
}

fn check_of(f: &File, ix: usize, spot: &Spot) -> String {
    let line = f.lines[ix];
    let raw = match spot {
        Spot::Cell(at) => unescaped(&line[at.clone()]),
        Spot::Token(at, _) => {
            let inside = &line[at.start + TOKEN.len()..at.end];
            let whole = done_when::tokens(&line[at.clone()]);
            let closed = whole.first().is_some_and(|(_, closed)| *closed);
            unescaped(match closed {
                true => &inside[..inside.len() - 1],
                false => inside,
            })
        }
        Spot::Below(below, at) => f.lines[*below][at.clone()].to_string(),
        Spot::After(_) => String::new(),
    };
    match done_when::said(&raw) {
        Some(_) => raw,
        None => String::new(),
    }
}

/// The words of one item that can be changed.
pub(super) fn of_item(f: &File, it: &Item) -> Words {
    let ix = it.line as usize - 1;
    if !matches!(it.kind, Kind::Checkbox | Kind::Table) || own_line(f, ix).is_err() {
        return Words::default();
    }
    let text = text_span(f, ix, it).map(|at| text_of(f.lines[ix], &at));
    let check = check_spot(f, ix, it).map(|spot| check_of(f, ix, &spot));
    Words {
        text: text.ok(),
        check: check.ok(),
    }
}

fn with_text(f: &File, ix: usize, it: &Item, was: &str, new: &str) -> Result<String, String> {
    let line = f.lines[ix];
    let span = text_span(f, ix, it)?;
    if text_of(line, &span) != was {
        return Err(STALE.into());
    }
    if !done_when::tokens(new).is_empty() {
        return Err("Change the acceptance check in its own field, not in the text".into());
    }
    if it.kind == Kind::Table && new.contains('|') {
        return Err("The app cannot write a | into the text of a table row. Leave it out, or change it in the file".into());
    }
    // a check in the text stays as it is written, after the words
    let own = &line[span.clone()];
    let checks = done_when::tokens(own).into_iter().map(|(at, _)| &own[at]);
    let words = marks::split_end(new).0;
    let all: Vec<&str> = std::iter::once(words).chain(checks).collect();
    // and its goal, value and effort after that, where they are read
    let end = &new[words.len()..];
    Ok(put(line, span, &format!("{}{end}", all.join(" "))))
}

/// The line that changes, and what it is then.
fn with_check(
    f: &File,
    ix: usize,
    it: &Item,
    was: &str,
    new: &str,
) -> Result<(usize, String), String> {
    let line = f.lines[ix];
    let spot = check_spot(f, ix, it)?;
    if check_of(f, ix, &spot) != was {
        return Err(STALE.into());
    }
    let token = |start: &str| -> Result<String, String> {
        let all = format!("{start} {new})");
        let whole = |t: &[(Range<usize>, bool)]| matches!(t, [(at, true)] if *at == (0..all.len()));
        if !whole(&done_when::tokens(&all)) {
            return Err(
                "Close every bracket in the check, so that it is clear where it ends. One between backticks does not count"
                    .into(),
            );
        }
        Ok(match it.kind {
            Kind::Table => all.replace('|', "\\|"),
            _ => all,
        })
    };
    let own = match spot {
        Spot::Cell(at) if new.is_empty() => put_cell(line, at, "—"),
        Spot::Cell(at) => put_cell(line, at, &new.replace('|', "\\|")),
        Spot::Token(_, span) if new.is_empty() => {
            let left = text_of(line, &span);
            put(line, span, &left)
        }
        Spot::Token(at, _) => {
            let start = &line[at.start..at.start + TOKEN.len()];
            put(line, at.clone(), &token(start)?)
        }
        Spot::Below(..) if new.is_empty() => {
            return Err("This check has a line of its own. Take that line out in the file".into())
        }
        Spot::Below(below, at) => return Ok((below, put(f.lines[below], at, new))),
        Spot::After(at) => put(line, at..at, &format!(" {}", token("(done when:")?)),
    };
    Ok((ix, own))
}

/// The change of an item's text or check. That other items still find it is judged by the caller, who has all files.
pub(super) fn plan_item(
    f: &File,
    role: &FileRole,
    (line, hash): (u32, &str),
    part: Part,
    was: &str,
    to: &str,
) -> Result<(String, Noted), String> {
    let before = parse::parse_markdown(f.name, f.text, role);
    let it = find(&before, line, hash)?;
    if !matches!(it.kind, Kind::Checkbox | Kind::Table) {
        return Err(ELSEWHERE.into());
    }
    let ix = line as usize - 1;
    own_line(f, ix)?;
    let new = match part {
        Part::Text => as_one_line(&seen(to, was), "The text", MAX_WORDS)?,
        Part::Check if to.trim().is_empty() => String::new(),
        Part::Check => as_one_line(&seen(to, was), "The check", done_when::MAX_CHECK)?,
    };
    if new == was {
        return Err(SAME.into());
    }
    let says = done_when::said(&new);
    if says.is_none() && (part == Part::Text || !new.is_empty()) {
        return Err("Write what it should say".into());
    }
    let (at, own) = match part {
        Part::Text => (ix, with_text(f, ix, it, was, &new)?),
        Part::Check => with_check(f, ix, it, was, &new)?,
    };
    if it.kind == Kind::Table && !cells_stay(f.lines[at], &own) {
        return Err(UNREAD.into());
    }
    let text = f.with_line(at, &own);
    let after = parse::parse_markdown(f.name, &text, role);
    if after.len() != before.len() {
        return Err(UNREAD.into());
    }
    let now = others_stay(&before, &after, line)?;
    let file = File::of(f.name, text.as_bytes())?;
    if now.row_id != it.row_id {
        return Err("The id at the start of the text has to stay as it is: other rows and the saved record name the item by it".into());
    }
    if now.state != it.state {
        return Err(format!(
            "With these words the item would be read as {} instead of {}. Change that in the file",
            word(now.state),
            word(it.state)
        ));
    }
    if priority_now(&file, &now) != priority_now(f, it) {
        return Err(
            "These words would change the item's priority. Change the priority on its own".into(),
        );
    }
    let reads = |i: &Item| parse::plain(i.whole());
    let as_given = match part {
        Part::Text => {
            let (words, says) = match it.kind {
                Kind::Table => (new.as_str(), it.source.marks.clone()),
                _ => marks::split_end(&new),
            };
            let (said, new) = (reads(&now), parse::plain(words));
            now.done_when == it.done_when
                && now.source.marks == says
                && match it.kind {
                    Kind::Table => format!(" — {said} — ").contains(&format!(" — {new} — ")),
                    _ => said == new,
                }
        }
        Part::Check => {
            now.done_when == says && reads(&now) == reads(it) && now.source.marks == it.source.marks
        }
    };
    if !as_given || now.kind != it.kind || now.depends != it.depends {
        return Err(UNREAD.into());
    }
    let double = |i: &Item| i.line != line && i.title() == now.title();
    if now.title() != it.title() && before.iter().any(double) {
        return Err(format!("This item is in the list already: {}", now.title()));
    }
    let what = match part {
        Part::Text => "text",
        Part::Check => "check",
    };
    let hashes = vec![it.hash.clone(), now.hash];
    Ok((text, Noted::row(what, it.row_id.clone(), hashes)))
}

/// Whether every other item still waits for the same ones, in all files, once `file` says `new`.
pub(super) fn named_stay(root: &Path, file: &str, line: u32, new: &str) -> Result<(), String> {
    let (before, after) = (
        all_items(root, None).0,
        all_items(root, Some((file, new))).0,
    );
    let (old, now) = (waits(&before), waits(&after));
    let other = |n: usize| before[n].file != file || before[n].line != line;
    if old.len() != now.len() || (0..old.len()).any(|n| other(n) && old[n] != now[n]) {
        return Err("Another item names this one by its text, or would then wait for it by mistake. Change both in the file".into());
    }
    Ok(())
}

/// Where the parts of a goal are in its line.
struct GoalSpans {
    text: Range<usize>,
    check: Option<Range<usize>>,
    /// In a list: from the end of the outcome to the start of the check.
    mark: Option<Range<usize>>,
    table: bool,
}

fn goal_spans(f: &File, g: &Goal) -> Result<GoalSpans, String> {
    let ix = g.line as usize - 1;
    let line = f.lines[ix];
    if let Some((header, _)) = f.table(ix) {
        let (_, text, check, _) = goals::columns(&header).ok_or(STALE)?;
        let all = cells(line, true);
        if all.len() != header.len() {
            return Err(CELLS.into());
        }
        return Ok(GoalSpans {
            text: all[text].clone(),
            check: check.map(|c| all[c].clone()),
            mark: None,
            table: true,
        });
    }
    let (body, mark) = goals::in_list_row(line).ok_or(STALE)?;
    if f.goes_on(ix) {
        return Err(MORE_LINES.into());
    }
    let end = mark.as_ref().map_or(body.end, |m| m.start);
    let said = &line[body.start..end];
    let id = after_id(said);
    let rest = &said[id..];
    let bare = rest.trim_start_matches([']', ':', '.', ')', ' ', '-', '–', '—']);
    let text = trimmed(line, end - bare.len()..end);
    // "[G1](page) Fast": the id alone is the link
    let link = bare.len() == rest.len() && rest.starts_with('(');
    if id == 0 || link || !is_whole(&line[text.clone()]) {
        return Err(MARKS.into());
    }
    Ok(GoalSpans {
        text,
        check: mark.as_ref().map(|m| m.end..body.end),
        mark,
        table: false,
    })
}

fn goal_check(line: &str, at: &GoalSpans) -> Result<String, String> {
    let raw = at.check.clone().map_or("", |c| &line[c]);
    if !at.table && !is_whole(raw) {
        return Err(MARKS.into());
    }
    Ok(match goals::said(raw) {
        Some(_) if at.table => unescaped(raw),
        Some(_) => raw.trim().to_string(),
        None => String::new(),
    })
}

fn goal_text(line: &str, at: &GoalSpans) -> String {
    match at.table {
        true => unescaped(&line[at.text.clone()]),
        false => line[at.text.clone()].to_string(),
    }
}

fn find_goal<'a>(all: &'a [Goal], line: u32, id: &str) -> Result<&'a Goal, String> {
    all.iter()
        .find(|g| g.line == line && g.id == id)
        .ok_or_else(|| STALE.to_string())
}

fn is_goals_file(root: &Path, file: &str) -> Result<(), String> {
    match goals::files(&manifest::read(root))
        .iter()
        .any(|f| f == file)
    {
        true => Ok(()),
        false => Err(format!(
            "{file} is not a file this project's goals are read from"
        )),
    }
}

/// The words of one goal that can be changed.
pub fn goal(root: &Path, file: &str, line: u32, id: &str) -> Result<Words, String> {
    is_goals_file(root, file)?;
    let bytes = read(root, file)?;
    let f = File::of(file, &bytes)?;
    let all = goals::parse(file, f.text);
    let g = find_goal(&all, line, id)?;
    own_line(&f, line as usize - 1)?;
    let at = goal_spans(&f, g)?;
    let l = f.lines[line as usize - 1];
    Ok(Words {
        text: Some(goal_text(l, &at)),
        check: match at.table && at.check.is_none() {
            true => None,
            false => goal_check(l, &at).ok(),
        },
    })
}

pub(super) fn plan_goal(
    root: &Path,
    f: &File,
    (line, id): (u32, &str),
    part: Part,
    was: &str,
    to: &str,
) -> Result<(String, Noted), String> {
    is_goals_file(root, f.name)?;
    let (before, unnamed) = goals::parse_all(f.name, f.text);
    let g = find_goal(&before, line, id)?;
    let ix = line as usize - 1;
    own_line(f, ix)?;
    let at = goal_spans(f, g)?;
    let l = f.lines[ix];
    let (now, what) = match part {
        Part::Text => (goal_text(l, &at), "The goal"),
        Part::Check => (goal_check(l, &at)?, "The success check"),
    };
    if now != was {
        return Err(STALE.into());
    }
    let mut new = match to.trim().is_empty() && part == Part::Check {
        true => String::new(),
        false => as_one_line(&seen(to, was), what, MAX_WORDS)?,
    };
    if part == Part::Text && at.mark.is_some() {
        // the stop before "Success check:" is there already
        let end = new.trim_end_matches(['.', ';', ',', ' ']).len();
        new.truncate(end);
    }
    if new == was {
        return Err(SAME.into());
    }
    let says = goals::said(&new);
    if says.is_none() && (part == Part::Text || !new.is_empty()) {
        return Err("Write what it should say".into());
    }
    let (cell, table) = (new.replace('|', "\\|"), at.table);
    let own = match (part, table) {
        (Part::Text, true) => put_cell(l, at.text, &cell),
        (Part::Text, false) => put(l, at.text, &new),
        (Part::Check, true) => {
            let c = at.check.ok_or("This table has no column for the success check. Add one in the file, such as Success check")?;
            put_cell(l, c, if new.is_empty() { "—" } else { &cell })
        }
        (Part::Check, false) => match (at.mark, at.check) {
            (Some(m), Some(c)) if new.is_empty() => match is_whole(&l[m.start..c.end]) {
                true => put(l, m.start..c.end, ""),
                false => return Err(MARKS.into()),
            },
            (_, Some(c)) => {
                let blank = if l[..c.start].ends_with(' ') { "" } else { " " };
                put(l, c, &format!("{blank}{new}"))
            }
            _ => {
                let stop = match l[..at.text.end].ends_with(['.', '!', '?']) {
                    true => "",
                    false => ".",
                };
                let end = at.text.end;
                put(l, end..end, &format!("{stop} Success check: {new}"))
            }
        },
    };
    if table && !cells_stay(l, &own) {
        return Err(UNREAD.into());
    }
    let text = f.with_line(ix, &own);
    let (after, now_unnamed) = goals::parse_all(f.name, &text);
    let mut want = before.clone();
    let mine = want.iter_mut().find(|x| x.id == id).ok_or(STALE)?;
    match part {
        Part::Text => mine.text = says.clone().unwrap_or_default(),
        Part::Check => mine.check = says.clone(),
    }
    // a full stop at the end of the outcome is not lost when a check comes after it
    // a long outcome is shortened together with the id before it
    let words = parse::plain(&new);
    let shortened = |a: &Goal| {
        let start = a.text.strip_suffix('…');
        part == Part::Text && start.is_some_and(|s| s.chars().count() > 200 && words.starts_with(s))
    };
    let same = |(a, b): (&Goal, &Goal)| {
        let bare = |s: &str| s.trim_end_matches('.').to_string();
        a == b
            || a.id == id && shortened(a) && (a.line, &a.check) == (b.line, &b.check)
            || part == Part::Check
                && a.id == id
                && (&a.id, a.line, &a.check) == (&b.id, b.line, &b.check)
                && bare(&a.text) == bare(&b.text)
    };
    if after.len() != want.len() || !after.iter().zip(&want).all(same) || unnamed != now_unnamed {
        return Err(UNREAD.into());
    }
    rest_stays(root, f, &text)?;
    let hash = |i: usize, all: &[Goal]| {
        let g = &all[i];
        let check = g.check.as_deref().unwrap_or("");
        crate::queue::item_hash(&format!("{} — {check}", g.text))
    };
    let n = before.iter().position(|x| x.id == id).ok_or(STALE)?;
    let hashes = vec![hash(n, &before), hash(n, &after)];
    let what = match part {
        Part::Text => "goal",
        Part::Check => "goalCheck",
    };
    Ok((text, Noted::row(what, Some(id.into()), hashes)))
}

/// A file with goals or a design can also be one that items or decisions are read from: they have to say what they said.
fn rest_stays(root: &Path, f: &File, new: &str) -> Result<(), String> {
    let same = match trackers(root).into_iter().find(|t| t.file == f.name) {
        None => true,
        Some(t) => {
            let items = |text: &str| -> Vec<Item> {
                let role = t.items.as_ref();
                role.map_or(vec![], |r| parse::parse_markdown(f.name, text, r))
            };
            let log = |text: &str| -> Vec<LogEntry> {
                let all = t.log.map_or(vec![], |k| decisions::parse(f.name, text, k));
                // lines above can come and go
                let at = |e| LogEntry { line: 0, ..e };
                all.into_iter().map(at).collect()
            };
            let (old, now) = (items(f.text), items(new));
            old.len() == now.len()
                && old.iter().zip(&now).all(|(a, b)| said(a) == said(b))
                && log(f.text) == log(new)
        }
    };
    match same {
        true => Ok(()),
        false => Err(
            "A work item or a decision is read from these lines too. Change it in the file".into(),
        ),
    }
}

/// The section that says what the product will not do: the line of its heading, and its lines without empty ones around them.
fn not_for(f: &File) -> Result<(u32, Range<usize>), String> {
    let [purpose, users, section] = design_doc::read(f.text).sections;
    let s = section.ok_or(STALE)?;
    if [purpose, users].iter().flatten().any(|o| o.line == s.line) {
        return Err("One heading covers this and what the product is for or who uses it. Give it a heading of its own in the file".into());
    }
    let empty = |i: &usize| {
        let l = f.lines[*i];
        l.chars().all(|c| c.is_whitespace() || "-=*_".contains(c))
    };
    let mut at = s.line as usize..(s.end as usize).min(f.lines.len());
    while at
        .clone()
        .next()
        .is_some_and(|i| f.lines[i].trim().is_empty())
    {
        at.start += 1;
    }
    // also a rule before the next heading
    while at.clone().next_back().is_some_and(|i| empty(&i)) {
        at.end -= 1;
    }
    let other = |l: &str| is_fence(l) || l.contains("<!--") || l.contains("-->");
    let lines = s.line + 1..=s.end;
    let plain = design_doc::same_around((f.text, lines.clone()), (f.text, lines));
    if s.cut || at.is_empty() || !plain || f.lines[at.clone()].iter().any(|l| other(l)) {
        return Err("This section holds more than plain text, such as headings, code or a comment, or is too long. Change it in the file".into());
    }
    Ok((s.line, at))
}

fn is_fence(l: &str) -> bool {
    l.trim_start().starts_with("```") || l.trim_start().starts_with("~~~")
}

/// The file whose section the brief shows.
fn not_for_file(root: &Path) -> Result<String, String> {
    let said = brief::read(root).not_for;
    said.map(|t| t.file)
        .ok_or_else(|| "No section says what the product will not do. Write one in the file".into())
}

/// What the product will not do, as the design document has it.
pub fn section(root: &Path) -> Result<Section, String> {
    let file = not_for_file(root)?;
    let bytes = read(root, &file)?;
    let f = File::of(&file, &bytes)?;
    let (_, at) = not_for(&f)?;
    let text = f.lines[at].join("\n");
    Ok(Section { file, text })
}

/// A new line of a section. One that is there already stays as it is, whatever is in it.
fn section_line(l: &str, old: &[&str]) -> Result<String, String> {
    if old.contains(&l) {
        return Ok(l.into());
    }
    let l = seen(l, &old.join("\n"));
    let l = plain_text(&l.replace('\t', "    ")).replace("<!--", "< !--");
    let l = l.trim_end().replace("-->", "-- >");
    let rule = l.trim().len() > 1 && l.trim().chars().all(|c| matches!(c, '-' | '='));
    if is_fence(&l) || rule {
        return Err("A code block or a line of dashes cannot be written here. Leave it out, or change it in the file".into());
    }
    Ok(l)
}

pub(super) fn plan_not_for(
    root: &Path,
    f: &File,
    was: &str,
    to: &str,
) -> Result<(String, Noted), String> {
    if not_for_file(root)? != f.name {
        return Err(STALE.into());
    }
    let (line, at) = not_for(f)?;
    let old = &f.lines[at.clone()];
    if old.join("\n") != was {
        return Err(STALE.into());
    }
    if to.chars().count() > MAX_SECTION {
        return Err(format!("The text is longer than {MAX_SECTION} characters"));
    }
    let mut new = to
        .lines()
        .map(|l| section_line(l, old))
        .collect::<Result<Vec<_>, _>>()?;
    let is_empty = |l: Option<&String>| l.is_some_and(|l| l.trim().is_empty());
    while is_empty(new.last()) {
        new.pop();
    }
    while is_empty(new.first()) {
        new.remove(0);
    }
    if goals::said(&new.join("\n")).is_none() {
        return Err("Write what the product will not do".into());
    }
    if new == *old {
        return Err(SAME.into());
    }
    let text = with_lines(f, at.clone(), &new);
    let (before, after) = (design_doc::read(f.text), design_doc::read(&text));
    // as `design_doc` reads a section
    let marks = |l: &&str| l.chars().all(|c| c.is_whitespace() || "|-:=*_".contains(c));
    let words: Vec<&str> = new
        .iter()
        .map(String::as_str)
        .filter(|l| !marks(l))
        .map(str::trim)
        .collect();
    let says = |r: &design_doc::Read, n: usize| {
        let s = r.sections[n].as_ref();
        s.map(|s| (s.text.clone(), s.cut))
    };
    let first = at.start as u32 + 1;
    let around = design_doc::same_around(
        (f.text, first..=at.end as u32),
        (&text, first..=(at.start + new.len()) as u32),
    );
    let as_given = after.sections[2].as_ref().is_some_and(|s| s.line == line)
        && says(&after, 2) == Some((words.join("\n"), false));
    if !around
        || !as_given
        || (0..2).any(|n| says(&before, n) != says(&after, n))
        || before.unclear != after.unclear
    {
        return Err(UNREAD.into());
    }
    rest_stays(root, f, &text)?;
    // the manifest can name the same file for the goals
    let goals = |text: &str| {
        let (all, unnamed) = goals::parse_all(f.name, text);
        let at = |g| Goal { line: 0, ..g };
        (all.into_iter().map(at).collect::<Vec<_>>(), unnamed)
    };
    if is_goals_file(root, f.name).is_ok() && goals(f.text) != goals(&text) {
        return Err(
            "A goal would be read from these lines too. Reword it, or change it in the file".into(),
        );
    }
    let hashes = [old.join("\n"), new.join("\n")].map(|t| crate::queue::item_hash(&t));
    Ok((text, Noted::row("notFor", None, hashes.to_vec())))
}

/// The file with other lines in the place of these. Lines that are the same at the start and the end keep their bytes.
fn with_lines(f: &File, at: Range<usize>, new: &[String]) -> String {
    let old = &f.lines[at.clone()];
    let same = old.iter().zip(new).take_while(|(a, b)| *a == b).count();
    let most = old.len().min(new.len()) - same;
    let ends = old.iter().rev().zip(new.iter().rev()).take(most);
    let tail = ends.take_while(|(a, b)| *a == b).count();
    let (from, to) = (at.start + same, at.end - tail);
    let new = &new[same..new.len() - tail];
    let end = match f.text.contains("\r\n") {
        true => "\r\n",
        false => "\n",
    };
    let start = f.start(from);
    if new.is_empty() {
        return put(f.text, start..f.start(to), "");
    }
    let all = new.join(end);
    if from < to {
        // the end of the last line stays
        let last = f.start(to - 1) + f.lines[to - 1].len();
        return put(f.text, start..last, &all);
    }
    match start == f.text.len() && !f.text.ends_with('\n') {
        true => put(f.text, start..start, &format!("{end}{all}")),
        false => put(f.text, start..start, &format!("{all}{end}")),
    }
}

#[cfg(test)]
#[path = "edit_words_tests.rs"]
mod tests;
