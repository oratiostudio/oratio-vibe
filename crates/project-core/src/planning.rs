//! Who an item is for, when it is due and which milestone it belongs to, where a tracker says so
//! (docs/specs/managed-program.md, 6.4): an "Owner", "Due" or "Milestone" table column, or `(owner: …)`,
//! `(due: 2027-01-15)` or `(milestone: …)` in a row. A date is what was typed; nothing is forecast or guessed.
//!
//! Also its acceptance check (docs/specs/companion.md, section 5): a "Done when" column, `(done when: …)` in the row, or an
//! indented line under a list row that starts with "Done when:". The first of these that says something stands. Brackets inside
//! the token are counted, so `(done when: the export (CSV) opens)` is whole; one that is never closed is not read, and a token
//! that starts between backticks is only quoted.

use crate::handoff::{ApprovedItem, HeldItem};
use crate::parse::{clean, norm, plain, split_row};
use crate::{Item, Kind, Project};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::OnceLock;

/// What one row says. `owner`, `milestone` and `done_when` are as private as an item's text.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Planned {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    /// `YYYY-MM-DD`, a day that exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub milestone: Option<String>,
    /// What was written for the date when it is no date of that form.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bad_due: Option<String>,
    /// The acceptance check, in the words of the tracker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done_when: Option<String>,
}

const MAX_FIELD: usize = 80;
/// The longest acceptance check, in characters.
pub const MAX_CHECK: usize = 300;

impl Planned {
    /// The first value of a field stands: a column is read before the text of the row.
    fn put(&mut self, field: &str, value: &str) {
        let Some(said) = crate::goals::said(value) else {
            return;
        };
        if field == CHECK {
            // `value` is whole: a cell or a token is read as far as a check may go, and says when it was cut
            let mut check: String = value.chars().take(MAX_CHECK).collect();
            if check.len() < value.len() {
                check.pop();
                check.push('…');
            }
            self.done_when.get_or_insert(check);
            return;
        }
        let value: String = said.chars().take(MAX_FIELD).collect();
        match field {
            "owner" => _ = self.owner.get_or_insert(value),
            "milestone" => _ = self.milestone.get_or_insert(value),
            _ if self.due.is_none() && self.bad_due.is_none() => {
                if is_date(&value) {
                    self.due = Some(value);
                } else {
                    self.bad_due = Some(value);
                }
            }
            _ => {}
        }
    }
}

fn is_date(s: &str) -> bool {
    let b = s.as_bytes();
    let shaped = b.len() == 10
        && b.iter().enumerate().all(|(n, c)| match n {
            4 | 7 => *c == b'-',
            _ => c.is_ascii_digit(),
        });
    if !shaped {
        return false;
    }
    let num = |r: std::ops::Range<usize>| s[r].parse::<u32>().unwrap_or(0);
    let (y, m, d) = (num(0..4), num(5..7), num(8..10));
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let days = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => 28 + u32::from(leap),
        _ => 0,
    };
    (1..=days).contains(&d)
}

const CHECK: &str = "done when";

/// Whether a table column holds the acceptance check.
pub(crate) fn is_check_header(header: &str) -> bool {
    matches!(
        norm(header).trim(),
        "done when" | "acceptance" | "acceptance check" | "acceptance criteria"
    )
}

const TOKEN: &[u8] = b"(done when:";

/// One `(done when: …)` in a text: where it starts and, when its bracket is closed, the place after it.
struct Token {
    start: usize,
    end: Option<usize>,
}

impl Token {
    fn inside<'a>(&self, text: &'a str) -> Option<&'a str> {
        Some(&text[self.start + TOKEN.len()..self.end? - 1])
    }
}

/// The place after the code span that starts at `at`, when there is one.
fn span_end(text: &str, at: usize) -> Option<usize> {
    // `at` may be inside a character: only bytes are looked at
    let rest = text.as_bytes()[at..].strip_prefix(b"`")?;
    Some(at + rest.iter().position(|b| *b == b'`')? + 2)
}

/// Each token of `text`. With `quoting`, one that starts between backticks is only quoted and is left out.
fn check_tokens(text: &str, quoting: bool) -> Vec<Token> {
    let bytes = text.as_bytes();
    let mut out = vec![];
    let mut at = 0;
    while at < bytes.len() {
        if let Some(end) = span_end(text, at).filter(|_| quoting) {
            at = end;
            continue;
        }
        let here = bytes.get(at..at + TOKEN.len());
        if !here.is_some_and(|s| s.eq_ignore_ascii_case(TOKEN)) {
            at += 1;
            continue;
        }
        let (mut i, mut depth, mut end) = (at + TOKEN.len(), 1, None);
        while i < bytes.len() && end.is_none() {
            if let Some(after) = span_end(text, i) {
                i = after;
                continue;
            }
            match bytes[i] {
                b'(' => depth += 1,
                b')' => depth -= 1,
                _ => {}
            }
            i += 1;
            if depth == 0 {
                end = Some(i);
            }
        }
        out.push(Token { start: at, end });
        at = end.unwrap_or(bytes.len());
    }
    out
}

/// `text` with each acceptance check replaced by as many spaces, so that the words of a check are not taken for what the row says
/// of its state, priority, dependencies or claims. Places in the text stay where they were. A check that the short text of a long
/// row cuts off goes to the end.
pub(crate) fn blank_check(text: &str) -> Cow<'_, str> {
    let mut out = Cow::Borrowed(text);
    for t in check_tokens(text, true) {
        let cut = text.ends_with('…').then_some(text.len());
        if let Some(end) = t.end.or(cut) {
            out.to_mut()
                .replace_range(t.start..end, &" ".repeat(end - t.start));
        }
    }
    out
}

/// Where a check starts in a text, quoted or not.
fn token_at(text: &str) -> Option<usize> {
    check_tokens(text, false).first().map(|t| t.start)
}

/// A row's text up to its acceptance check, for where the check may not leave. All that follows goes too: without the marks that
/// the short text of a row has lost, nothing says for sure where a check ends.
pub fn without_check(text: &str) -> &str {
    token_at(text).map_or(text, |at| text[..at].trim_end())
}

/// One task row, its check, and its text without the check's cell where a table has one.
struct Checked {
    row: Item,
    check: Option<String>,
    bare: Option<String>,
}

/// The task rows of the project at `root` with what is known of their checks.
fn checked_rows(root: &Path) -> Vec<Checked> {
    let mut rows = crate::scan::task_rows(root);
    for (n, r) in rows.iter_mut().enumerate() {
        r.id = format!("i{n}");
    }
    let planned = read(root, &rows);
    let mut files: HashMap<String, BTreeMap<u32, String>> = HashMap::new();
    rows.into_iter()
        .map(|row| {
            let bare = files
                .entry(row.file.clone())
                .or_insert_with(|| columns(&tracker_text(root, &row.file)).bare);
            Checked {
                bare: bare
                    .get(&row.line)
                    .filter(|_| row.kind == Kind::Table)
                    .cloned(),
                check: planned.get(&row.id).and_then(|p| p.done_when.clone()),
                row,
            }
        })
        .collect()
}

/// The prompt of a session (`taskPrompt` in the window) without any check of the project at `root`, for a repository whose text
/// is withheld. The window writes the check between `«` and `»` and takes both marks out of the check itself. A check that the
/// row's text holds is taken out too: a token as far as the file and line that follow the text, a table cell with the text of
/// its row, found by those or by its words.
pub fn withhold_from_prompt(root: &Path, prompt: &str) -> String {
    static CLAUSE: OnceLock<Regex> = OnceLock::new();
    static PLACE: OnceLock<Regex> = OnceLock::new();
    let clause = CLAUSE
        .get_or_init(|| Regex::new("Its check, copied from the tracker: «[^»]*»\\.?").unwrap());
    let place = PLACE.get_or_init(|| Regex::new(r#"" \([^"]*?:\d+[,)]"#).unwrap());
    let mut said = clause
        .replace_all(
            prompt,
            "Its check is withheld: read it in the tracker, at the file and line above.",
        )
        .into_owned();
    while let Some(at) = token_at(&said) {
        // the last one: a check can hold what looks like a place
        let end = place
            .find_iter(&said[at..])
            .last()
            .map_or(said.len(), |m| at + m.start());
        said.replace_range(at..end, "");
    }
    for c in checked_rows(root) {
        let Some(bare) = &c.bare else {
            continue;
        };
        // the text quoted before this row's file and line, also when its cells changed since the window read it
        let here = format!("\" ({}:{}", c.row.file, c.row.line);
        let start = said.find(": \"").map(|at| at + 3);
        let end = said
            .match_indices(&here)
            .find(|(at, _)| !said[at + here.len()..].starts_with(|d: char| d.is_ascii_digit()));
        if let (Some(start), Some((end, _))) = (start, end) {
            if start <= end {
                said.replace_range(start..end, bare);
            }
        }
        said = said.replace(&c.row.text, bare);
    }
    said
}

/// The acceptance check of one of the items of `p`.
pub fn check_of<'a>(p: &'a Project, it: &Item) -> Option<&'a str> {
    // other lists of a project number their rows too
    let own = p
        .items
        .iter()
        .any(|x| x.id == it.id && x.file == it.file && x.line == it.line);
    own.then(|| p.planned.get(&it.id)?.done_when.as_deref())?
}

/// Set the check of each approved item from the tracker, whatever was sent. Without `open` it is only said that there is one and
/// where to read it, and no text of the queue repeats it.
pub fn fill_checks(root: &Path, items: &mut [ApprovedItem], held: &mut [HeldItem], open: bool) {
    let rows = checked_rows(root);
    let tables = rows.iter().any(|c| c.bare.is_some());
    for a in items {
        let same = |c: &&Checked| {
            c.row.file == a.file && c.row.hash == a.hash && c.row.section == a.section
        };
        let found = rows
            .iter()
            .find(|c| same(c) && c.row.line == a.line)
            .or_else(|| rows.iter().find(same));
        a.done_when = found.and_then(|c| {
            let check = c.check.as_ref()?;
            Some(match open {
                true => check.clone(),
                false => format!("withheld, read it at {}:{}", c.row.file, c.row.line),
            })
        });
        a.shown = match found {
            _ if open => None,
            Some(c) => c.bare.clone(),
            // the row changed since it was sent, so nothing says which part of the text was its check
            None => tables.then(|| AT_PLACE.to_string()),
        };
    }
    if open {
        return;
    }
    for h in held {
        if let Some(bare) = rows
            .iter()
            .find(|c| c.row.text == h.text)
            .and_then(|c| c.bare.as_ref())
        {
            h.text = bare.clone();
        }
        // a reason can quote another row
        if tables {
            h.reason = crate::share::safe_reason(&h.reason);
        }
    }
}

/// What the lines under the list row at `line` (from 1) give as its check. A line under a row nested in it is that row's.
fn check_below(lines: &[&str], line: usize) -> Option<String> {
    let indent = |l: &str| l.len() - l.trim_start().len();
    let own = indent(lines.get(line.checked_sub(1)?)?);
    let mut nested: Option<usize> = None;
    let mut in_code = false;
    for l in &lines[line..] {
        let t = l.trim_start();
        if t.is_empty() {
            continue;
        }
        let at = indent(l);
        if at <= own {
            break;
        }
        if t.starts_with("```") || t.starts_with("~~~") {
            in_code = !in_code;
        }
        if in_code {
            continue;
        }
        if nested.is_some_and(|n| at <= n) {
            nested = None;
        }
        if let Some(said) = check_line(l) {
            let value = plain(said);
            if nested.is_none() && crate::goals::said(&value).is_some() {
                return Some(value);
            }
        } else if nested.is_none() && crate::parse::is_list_row(t) {
            nested = Some(at);
        }
    }
    None
}

/// What an indented "Done when:" line says, with or without a bullet or a checkbox. Such a line is no item.
pub(crate) fn check_line(line: &str) -> Option<&str> {
    static R: OnceLock<Regex> = OnceLock::new();
    let r = R.get_or_init(|| {
        Regex::new(r"(?i)^\s+(?:(?:[-*+]|\d+[.)])\s+)?(?:\[[ xX~/\-]\]\s+)?[*_]*done when[*_]*\s*:[*_]*\s*(.*)$")
            .unwrap()
    });
    Some(r.captures(line)?.get(1)?.as_str())
}

fn field_of(header: &str) -> Option<&'static str> {
    if is_check_header(header) {
        return Some(CHECK);
    }
    match norm(header).trim() {
        "owner" => Some("owner"),
        "due" | "due date" => Some("due"),
        "milestone" => Some("milestone"),
        _ => None,
    }
}

/// The line under a table's header: `|---|`, `| - |` and `| :-: |` alike, as the row parser reads them.
fn divider(cells: &[String]) -> bool {
    !cells.is_empty()
        && cells.iter().all(|c| {
            let c = c.trim();
            c.contains('-') && c.chars().all(|c| c == '-' || c == ':')
        })
}

/// A table row's cells. A pipe written `\|` is part of a cell.
fn cells_of(line: &str) -> Vec<String> {
    split_row(&line.replace("\\|", "\u{1}"))
        .into_iter()
        .map(|c| c.replace('\u{1}', "|"))
        .collect()
}

/// The cells of those columns, by line number (from 1).
type Cells = BTreeMap<u32, Vec<(&'static str, String)>>;

/// What stands for a row's text where its cells cannot be told apart from its check.
const AT_PLACE: &str = "(the row, at its file and line)";

/// What the tables of a file say.
#[derive(Default)]
struct Tables {
    fields: Cells,
    /// By line number: the text of a row without its check columns, for every row that says something in one of them, or whose
    /// cells cannot be placed in a table that has one.
    bare: BTreeMap<u32, String>,
}

fn columns(text: &str) -> Tables {
    let mut out = Tables::default();
    let mut at: Vec<(usize, &'static str)> = Vec::new();
    let (mut width, mut status) = (0, None);
    let (mut in_code, mut in_table) = (false, false);
    let lines: Vec<&str> = text.lines().collect();
    for (n, line) in lines.iter().enumerate() {
        let t = line.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            in_code = !in_code;
        }
        if in_code || !t.starts_with('|') {
            at.clear();
            in_table = false;
            continue;
        }
        let cells = cells_of(line);
        // the header is the first line of a table, as the row parser reads it: a divider further down starts nothing
        if !in_table {
            in_table = true;
            if lines
                .get(n + 1)
                .is_some_and(|next| divider(&cells_of(next)))
            {
                width = cells.len();
                status = crate::parse::status_col(&cells);
                at = cells
                    .iter()
                    .enumerate()
                    .filter_map(|(c, h)| Some((c, field_of(h)?)))
                    .collect();
            }
            continue;
        }
        if divider(&cells) || at.is_empty() {
            continue;
        }
        let check = |c: &usize| at.iter().any(|(i, f)| i == c && *f == CHECK);
        let has_check = at.iter().any(|(_, f)| *f == CHECK);
        // A row of another width cannot be read by the header's places. A short one has lost its last cells, so what is there
        // of its check is still in place.
        if cells.len() > width {
            if has_check {
                out.bare.insert(n as u32 + 1, AT_PLACE.to_string());
            }
            continue;
        }
        let said = |c: &String| !matches!(c.trim(), "" | "—" | "-");
        if cells.iter().enumerate().any(|(c, x)| check(&c) && said(x)) {
            let rest: Vec<&str> = cells
                .iter()
                .enumerate()
                .filter(|(c, x)| !check(c) && Some(*c) != status && said(x))
                .map(|(_, x)| x.as_str())
                .take(2)
                .collect();
            let bare = match rest.is_empty() {
                true => AT_PLACE.to_string(),
                false => clean(&rest.join(" — ")),
            };
            out.bare.insert(n as u32 + 1, bare);
        }
        let short = cells.len() < width;
        let found: Vec<_> = at
            .iter()
            .filter(|(_, f)| !short || *f == CHECK)
            .filter_map(|(c, f)| {
                let cell = cells.get(*c)?;
                // a check is longer than a cell is otherwise read
                let value = if *f == CHECK {
                    plain(cell)
                } else {
                    clean(cell)
                };
                Some((*f, value))
            })
            .collect();
        if !found.is_empty() {
            out.fields.insert(n as u32 + 1, found);
        }
    }
    out
}

/// `line` is the row as the file has it: a token that it only quotes, between backticks, is not one.
fn tokens(planned: &mut Planned, text: &str, line: &str) {
    static R: OnceLock<Regex> = OnceLock::new();
    let r = R.get_or_init(|| Regex::new(r"(?i)\((owner|due|milestone):\s*([^()]+)\)").unwrap());
    let quoted: String = line
        .split('`')
        .skip(1)
        .step_by(2)
        .collect::<Vec<_>>()
        .join(" ");
    for c in r.captures_iter(text) {
        if !quoted.contains(&c[0]) {
            planned.put(&c[1].to_lowercase(), c[2].trim());
        }
    }
}

/// The check written as a token in the row. A token does not reach from one table cell into the next.
fn check_in_row(line: &str) -> Option<String> {
    let parts = match line.trim_start().starts_with('|') {
        true => cells_of(line),
        false => vec![line.to_string()],
    };
    parts.iter().find_map(|part| {
        check_tokens(part, true)
            .iter()
            .filter_map(|t| t.inside(part))
            .map(plain)
            .find(|v| crate::goals::said(v).is_some())
    })
}

/// A tracker file of the project, or nothing when it is not a file in it that the app reads.
fn tracker_text(root: &Path, file: &str) -> String {
    crate::manifest::resolve_inside(root, file)
        .filter(|f| std::fs::metadata(f).is_ok_and(|m| m.is_file() && m.len() <= 600_000))
        .and_then(|f| std::fs::read_to_string(f).ok())
        .unwrap_or_default()
}

/// What the rows of `items` say, by `Item::id`. A row that says nothing is left out. Only trackers are read: anyone can
/// word the title of an issue.
pub fn read(root: &Path, items: &[Item]) -> BTreeMap<String, Planned> {
    let mut files: HashMap<&str, (String, Tables)> = HashMap::new();
    let mut out = BTreeMap::new();
    for it in items.iter().filter(|i| i.kind != Kind::Issue) {
        let (text, table) = files.entry(&it.file).or_insert_with(|| {
            let text = tracker_text(root, &it.file);
            let table = columns(&text);
            (text, table)
        });
        let mut planned = Planned::default();
        for (field, value) in table.fields.get(&it.line).into_iter().flatten() {
            planned.put(field, value);
        }
        let lines: Vec<&str> = text.lines().collect();
        let line = lines
            .get((it.line as usize).saturating_sub(1))
            .copied()
            .unwrap_or_default();
        // what a check says, such as a date that it names, is not a field of the row
        tokens(
            &mut planned,
            &blank_check(it.full_text.as_deref().unwrap_or(&it.text)),
            line,
        );
        if let Some(check) = check_in_row(line) {
            planned.put(CHECK, &check);
        }
        if matches!(it.kind, Kind::Checkbox | Kind::Bullet) {
            if let Some(check) = check_below(&lines, it.line as usize) {
                planned.put(CHECK, &check);
            }
        }
        if planned != Planned::default() {
            out.insert(it.id.clone(), planned);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::{parse_markdown, role_for};

    fn read_text(text: &str) -> Vec<Planned> {
        let t = tempfile::tempdir().unwrap();
        std::fs::write(t.path().join("ROADMAP.md"), text).unwrap();
        let mut items = parse_markdown("ROADMAP.md", text, &role_for("ROADMAP.md").unwrap());
        for (n, it) in items.iter_mut().enumerate() {
            it.id = format!("i{n}");
        }
        let map = read(t.path(), &items);
        items
            .iter()
            .map(|i| map.get(&i.id).cloned().unwrap_or_default())
            .collect()
    }

    #[test]
    fn columns_and_tokens_are_read() {
        let got = read_text(
            "# Roadmap\n\n| Task | Status | Owner | Due date | Milestone |\n| --- | --- | --- | --- | --- |\n| One | todo | Ann | 2027-02-28 | v1 |\n| Two | todo | - | soon | TBD |\n\n- [ ] Three (owner: Bo) (due: 2028-02-29) (Milestone: v2)\n- [ ] Four (owner work) due 2027-01-01\n",
        );
        assert_eq!(
            (
                got[0].owner.as_deref(),
                got[0].due.as_deref(),
                got[0].milestone.as_deref()
            ),
            (Some("Ann"), Some("2027-02-28"), Some("v1"))
        );
        assert_eq!(
            got[1],
            Planned {
                bad_due: Some("soon".into()),
                ..Planned::default()
            }
        );
        assert_eq!(
            (
                got[2].owner.as_deref(),
                got[2].due.as_deref(),
                got[2].milestone.as_deref()
            ),
            (Some("Bo"), Some("2028-02-29"), Some("v2"))
        );
        assert_eq!(got[3], Planned::default());
    }

    #[test]
    fn short_dividers_pipes_and_quoted_tokens() {
        let got = read_text(
            "# Roadmap\n\n| Task | Status | Owner |\n|-|-|-|\n| Add a \\| b | todo | Ann |\n\n- [ ] Parse `(due: 2027-01-01)` in rows\n",
        );
        assert_eq!(got[0].owner.as_deref(), Some("Ann"));
        assert_eq!(got[1], Planned::default());
    }

    fn checks(text: &str) -> Vec<Option<String>> {
        read_text(text).into_iter().map(|p| p.done_when).collect()
    }

    #[test]
    fn a_check_is_read_from_a_column_the_row_or_the_line_below() {
        for head in [
            "Done when",
            "Acceptance",
            "Acceptance check",
            "Acceptance criteria",
        ] {
            let md = format!("# Roadmap\n| Task | Status | {head} |\n|---|---|---|\n| One | todo | **`ls`** shows a \\| b |\n| Two | todo | - |\n| Six (done when: it is in the row) | todo | |\n");
            assert_eq!(
                checks(&md),
                [
                    Some("ls shows a | b".into()),
                    None,
                    Some("it is in the row".into())
                ],
                "{head}"
            );
        }
        let md = "# Roadmap\n- [ ] Row A (Done When: the export (CSV) opens) (owner: Bo)\n- [ ] Row B (done when: `f(` is kept)\n- [ ] Row C\n\n  Done when: it works\n  Done when: not this one\n- [ ] Row D (done when: the row)\n  - Done when: the line\n- [ ] Row E\n  - [ ] Row F\n    Done when: of F\n- [ ] Row G\n  - a note\n    Done when: of the note\n  - Done when: of G\n- [ ] Row H\nDone when: not indented\n- [ ] Row I `(done when: quoted)`\n- [ ] Row J (done when: never closed\n- [ ] Row K (done when: TBD)\n  ```\n  Done when: in code\n  ```\n";
        let got = checks(md);
        let want = [
            Some("the export (CSV) opens"),
            Some("f( is kept"),
            Some("it works"),
            Some("the row"),
            None,
            Some("of F"),
            Some("of G"),
            None,
            None,
            None,
            None,
        ];
        assert_eq!(got, want.map(|w| w.map(String::from)));
        assert_eq!(read_text(md)[0].owner.as_deref(), Some("Bo"));
    }

    #[test]
    fn a_check_is_cut_at_its_limit_also_past_where_the_text_is_cut() {
        let long = "é".repeat(400);
        let md = format!(
            "# Roadmap\n- [ ] {} (done when: {long})\n",
            "word ".repeat(60)
        );
        assert_eq!(
            checks(&md),
            [Some(format!("{}…", "é".repeat(MAX_CHECK - 1)))]
        );
    }

    #[test]
    fn what_a_check_names_is_not_a_field_of_the_row() {
        let got =
            read_text("# Roadmap\n- [ ] A (done when: rows show (due: 2027-01-01) (owner: x))\n");
        assert_eq!(
            got[0],
            Planned {
                done_when: Some("rows show (due: 2027-01-01) (owner: x)".into()),
                ..Planned::default()
            }
        );
        assert_eq!(
            crate::org::priority_of("A (done when: no P0 is open)"),
            None
        );
    }

    #[test]
    fn a_withheld_text_loses_every_check() {
        assert_eq!(without_check("A (done when: x (y)) B"), "A");
        assert_eq!(without_check("A `(done when: z)`"), "A `");
        assert_eq!(without_check("plain  text"), "plain  text");
        // what follows the row's text in a prompt stays, also when the row's check never closes
        let open = "Pick up \"Fix (done when: no :( LLAMA\" (ROADMAP.md:3, under A). Read it.";
        assert_eq!(
            withhold_from_prompt(Path::new("/nowhere"), open),
            "Pick up \"Fix \" (ROADMAP.md:3, under A). Read it."
        );
        assert_eq!(blank_check("A (done when: no P0…").trim_end(), "A");
        let prompt = "Do \"A (done when: LLAMA)\" (R.md:2). Its check, copied from the tracker: «LLAMA (x) \"». In the pull request, say.";
        let said = withhold_from_prompt(Path::new("/nowhere"), prompt);
        assert!(!said.contains("LLAMA"), "{said}");
        assert!(
            said.contains("Its check is withheld") && said.ends_with("In the pull request, say.")
        );
    }

    #[test]
    fn approved_items_get_their_check_from_the_tracker_only() {
        let t = tempfile::tempdir().unwrap();
        std::fs::write(
            t.path().join("ROADMAP.md"),
            "# Roadmap\n- [ ] One\n  Done when: LLAMA\n- [ ] Two\n",
        )
        .unwrap();
        let items: Vec<ApprovedItem> = crate::scan::task_rows(t.path())
            .iter()
            .map(approved)
            .collect();
        let filled = |open: bool| {
            let mut items = items.clone();
            fill_checks(t.path(), &mut items, &mut [], open);
            items.into_iter().map(|i| i.done_when).collect::<Vec<_>>()
        };
        assert_eq!(filled(true), [Some("LLAMA".into()), None]);
        assert_eq!(
            filled(false),
            [Some("withheld, read it at ROADMAP.md:2".into()), None]
        );
    }

    #[test]
    fn a_check_in_a_table_never_leaves_with_a_withheld_queue_or_prompt() {
        let t = tempfile::tempdir().unwrap();
        let long = "LLAMA ".repeat(60);
        let md = format!("# Roadmap\n| ID | Status | Task | Done when | Acceptance criteria |\n|---|---|---|---|---|\n| — | todo | Shed | LLAMA stands \\| dry |\n|---|---|---|---|---|\n| — | todo | Door | LLAMA shuts | LLAMA locks |\n| — | todo | Roof | LLAMA a | pipe | more |\n| A1 | todo | Long | {long} | |\n\n| Done when | Task | Status |\n|---|---|---|\n| LLAMA first | | todo |\n");
        std::fs::write(t.path().join("ROADMAP.md"), md).unwrap();
        let rows = checked_rows(t.path());
        assert_eq!(rows.len(), 5);
        assert_eq!(rows[0].check.as_deref(), Some("LLAMA stands | dry"));
        let mut items: Vec<ApprovedItem> = rows.iter().map(|c| approved(&c.row)).collect();
        let mut held: Vec<HeldItem> = rows
            .iter()
            .map(|c| HeldItem {
                id: "h".into(),
                text: c.row.text.clone(),
                reason: format!("depends on a held item: {}", c.row.text),
            })
            .collect();
        fill_checks(t.path(), &mut items, &mut held, false);
        let shown: Vec<&str> = items.iter().filter_map(|i| i.shown.as_deref()).collect();
        assert_eq!(shown.len(), 5);
        assert!(
            !format!("{shown:?}{held:?}").contains("LLAMA"),
            "{shown:?}{held:?}"
        );
        for c in &rows {
            // also when the window still holds the text from before an edit
            for text in [c.row.text.as_str(), "Old — LLAMA before"] {
                let prompt = format!(
                    "Pick up this task in app: \"{text}\" (ROADMAP.md:{}). Read it.",
                    c.row.line
                );
                let said = withhold_from_prompt(t.path(), &prompt);
                assert!(!said.contains("LLAMA"), "{said}");
                assert!(said.ends_with("). Read it."), "{said}");
            }
        }
        // a row that changed since it was sent keeps none of its text
        let mut stale = vec![approved(&rows[1].row)];
        stale[0].hash = "gone".into();
        fill_checks(t.path(), &mut stale, &mut [], false);
        assert_eq!(stale[0].shown.as_deref(), Some(AT_PLACE));
    }

    #[test]
    fn an_item_without_a_check_takes_none_from_a_row_like_it() {
        let t = tempfile::tempdir().unwrap();
        std::fs::write(
            t.path().join("ROADMAP.md"),
            "# Roadmap\n- [ ] Write tests\n  Done when: parser covered\n- [ ] Write tests\n",
        )
        .unwrap();
        let mut items: Vec<ApprovedItem> = checked_rows(t.path())
            .iter()
            .map(|c| approved(&c.row))
            .collect();
        fill_checks(t.path(), &mut items, &mut [], true);
        assert_eq!(items[0].done_when.as_deref(), Some("parser covered"));
        assert_eq!(items[1].done_when, None);
    }

    fn approved(i: &Item) -> ApprovedItem {
        ApprovedItem {
            id: i.id.clone(),
            text: i.text.clone(),
            hash: i.hash.clone(),
            file: i.file.clone(),
            line: i.line,
            section: i.section.clone(),
            done_when: Some("forged".into()),
            shown: Some("forged".into()),
        }
    }

    #[test]
    fn only_a_day_that_exists_is_a_date() {
        for bad in [
            "2027-02-29",
            "2027-13-01",
            "2027-04-31",
            "2027-1-1",
            "15/01/2027",
            "2027-01-00",
        ] {
            assert!(!is_date(bad), "{bad}");
        }
    }
}
